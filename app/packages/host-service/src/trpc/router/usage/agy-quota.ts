/** Antigravity CLI quota from the same read-only Google login used by `agy`. */
import { execFile } from "node:child_process";
import { createHash, randomUUID } from "node:crypto";
import { mkdir, readFile, rename, rm, writeFile } from "node:fs/promises";
import { platform } from "node:os";
import { dirname, join } from "node:path";
import { promisify } from "node:util";
import { resolveAppHomeDir } from "@organon/agent-setup/paths";
import type { UsageAccount, UsageQuotaWindow } from "./types";

const execFileAsync = promisify(execFile);
const BASE_URLS = [
	"https://daily-cloudcode-pa.googleapis.com",
	"https://cloudcode-pa.googleapis.com",
];
const FETCH_TIMEOUT_MS = 10_000;

const BUCKETS: Record<string, string> = {
	"gemini-5h": "Session — Gemini Models",
	"gemini-weekly": "Weekly — Gemini Models",
	"3p-5h": "Session — Claude and GPT Models",
	"3p-weekly": "Weekly — Claude and GPT Models",
};

interface AgyAuth {
	token?: {
		access_token?: string;
		refresh_token?: string;
		expiry?: string | number;
	};
	email?: string;
}

function expiryMs(value: string | number | undefined): number {
	if (typeof value === "number") return value < 1e12 ? value * 1000 : value;
	if (typeof value === "string") {
		const numeric = Number(value);
		if (Number.isFinite(numeric))
			return numeric < 1e12 ? numeric * 1000 : numeric;
		return Date.parse(value);
	}
	return Number.POSITIVE_INFINITY;
}

const STALE_DETAIL = "Refreshes when Antigravity next runs.";
const EXPIRED_DETAIL = "Antigravity sign-in expired — run `agy` to refresh it.";

/**
 * Antigravity's access token lives about an hour and the app renews it from
 * the refresh token when it next runs, so a lapsed access token alone is not
 * a lost sign-in (as for Claude Code). Organon does not renew it itself: that
 * would mean using Antigravity's own OAuth client.
 */
export function classifyAgyToken(
	auth: AgyAuth,
	now = Date.now(),
): "live" | "token_stale" | "token_expired" {
	const expiry = expiryMs(auth.token?.expiry);
	if (!Number.isFinite(expiry) || expiry > now) return "live";
	return auth.token?.refresh_token ? "token_stale" : "token_expired";
}

interface AgyQuotaReading {
	windows: UsageQuotaWindow[];
	fetchedAt: Date;
	/** The sign-in it was read for (agyAccountId); another sign-in does not show it. */
	account: string | null;
}

/** The last quota read while the token was live, shown while it is stale. */
let lastGood: AgyQuotaReading | null = null;
let saving: Promise<void> = Promise.resolve();

/** In this host's data folder, so the reading outlives a restart. */
function lastAgyQuotaFile(): string {
	const base = process.env.HOST_MANIFEST_DIR?.trim();
	return join(
		base && base.length > 0
			? base
			: join(resolveAppHomeDir(), "host", "standalone"),
		"agy-quota.json",
	);
}

export async function saveLastAgyQuota(
	file: string,
	reading: AgyQuotaReading,
): Promise<void> {
	await mkdir(dirname(file), { recursive: true });
	const temp = `${file}.${randomUUID()}.tmp`;
	try {
		await writeFile(
			temp,
			JSON.stringify({
				windows: reading.windows,
				fetchedAt: reading.fetchedAt,
				account: reading.account,
			}),
		);
		await rename(temp, file);
	} catch (error) {
		await rm(temp, { force: true });
		throw error;
	}
}

/** Saves one at a time, each the newest reading, so an older one never lands last. */
function persistLastGood(): void {
	saving = saving
		.then(() =>
			lastGood ? saveLastAgyQuota(lastAgyQuotaFile(), lastGood) : undefined,
		)
		.catch(() => {});
}

/**
 * Who a reading belongs to: the account's email, else a short fingerprint of
 * its refresh token (Antigravity's login carries no email). Never the token.
 */
export function agyAccountId(auth: AgyAuth | null): string | null {
	if (auth?.email) return `email:${auth.email}`;
	const refreshToken = auth?.token?.refresh_token;
	if (!refreshToken) return null;
	const digest = createHash("sha256").update(refreshToken).digest("hex");
	return `refresh:${digest.slice(0, 16)}`;
}

export function readingFor(
	reading: AgyQuotaReading | null,
	account: string | null,
): AgyQuotaReading | null {
	return reading && account !== null && reading.account === account
		? reading
		: null;
}

export async function loadLastAgyQuota(
	file: string,
): Promise<AgyQuotaReading | null> {
	try {
		const raw = JSON.parse(await readFile(file, "utf8")) as {
			windows?: unknown;
			fetchedAt?: unknown;
			account?: unknown;
		};
		const fetchedAt = new Date(String(raw.fetchedAt));
		if (!Array.isArray(raw.windows) || Number.isNaN(fetchedAt.getTime())) {
			return null;
		}
		const windows: UsageQuotaWindow[] = [];
		for (const item of raw.windows as Record<string, unknown>[]) {
			if (
				typeof item?.id !== "string" ||
				typeof item.label !== "string" ||
				typeof item.usedPercent !== "number" ||
				!Number.isFinite(item.usedPercent)
			) {
				return null;
			}
			const resetsAt =
				typeof item.resetsAt === "string" ? new Date(item.resetsAt) : null;
			windows.push({
				id: item.id,
				label: item.label,
				usedPercent: Math.max(0, Math.min(100, item.usedPercent)),
				resetsAt:
					resetsAt && !Number.isNaN(resetsAt.getTime()) ? resetsAt : null,
			});
		}
		return {
			windows,
			fetchedAt,
			account: typeof raw.account === "string" ? raw.account : null,
		};
	} catch {
		return null;
	}
}

/** A window whose reset time has passed since the reading starts over. */
export function staleAgyWindows(
	windows: UsageQuotaWindow[],
	now = Date.now(),
): UsageQuotaWindow[] {
	return windows.map((window) =>
		window.resetsAt && window.resetsAt.getTime() <= now
			? { ...window, usedPercent: 0 }
			: window,
	);
}

async function readAgyAuth(): Promise<AgyAuth | null> {
	if (platform() !== "darwin") return null;
	try {
		const { stdout } = await execFileAsync(
			"security",
			["find-generic-password", "-s", "gemini", "-a", "antigravity", "-w"],
			{ timeout: 5_000 },
		);
		const raw = stdout.trim().replace(/^go-keyring-base64:/, "");
		const text = stdout.trim().startsWith("go-keyring-base64:")
			? Buffer.from(raw, "base64").toString("utf8")
			: raw;
		return JSON.parse(text) as AgyAuth;
	} catch {
		return null;
	}
}

export function mapAgyQuotaWindows(value: unknown): UsageQuotaWindow[] {
	const groups =
		typeof value === "object" && value !== null && "groups" in value
			? (value as { groups?: unknown }).groups
			: null;
	if (!Array.isArray(groups)) return [];
	const found = new Map<string, UsageQuotaWindow>();
	for (const group of groups) {
		if (!group || typeof group !== "object" || !("buckets" in group)) continue;
		const buckets = (group as { buckets?: unknown }).buckets;
		if (!Array.isArray(buckets)) continue;
		for (const bucket of buckets) {
			if (!bucket || typeof bucket !== "object") continue;
			const item = bucket as {
				bucketId?: unknown;
				remainingFraction?: unknown;
				resetTime?: unknown;
			};
			if (
				typeof item.bucketId !== "string" ||
				!BUCKETS[item.bucketId] ||
				typeof item.remainingFraction !== "number"
			)
				continue;
			const reset =
				typeof item.resetTime === "string" ? new Date(item.resetTime) : null;
			found.set(item.bucketId, {
				id: item.bucketId,
				label: BUCKETS[item.bucketId] as string,
				usedPercent: Math.round(
					(1 - Math.max(0, Math.min(1, item.remainingFraction))) * 100,
				),
				resetsAt: reset && !Number.isNaN(reset.getTime()) ? reset : null,
			});
		}
	}
	return Object.keys(BUCKETS).flatMap((id) => {
		const window = found.get(id);
		return window ? [window] : [];
	});
}

export async function fetchAgyAccounts(): Promise<UsageAccount[]> {
	const auth = await readAgyAuth();
	const accessToken = auth?.token?.access_token;
	if (!accessToken) return [];
	const base = {
		agent: "agy" as const,
		credentialKind: "subscription" as const,
		accountKey: "keychain:gemini:antigravity",
		sourceLabel: "Keychain",
		email: auth?.email ?? null,
		plan: null,
		creditsBalance: null,
		extraUsage: null,
		selection: null,
		isDefault: false,
		fetchedAt: new Date(),
	};
	const lapsedAccount = async (
		lapsed: "token_stale" | "token_expired",
	): Promise<UsageAccount> => {
		if (lapsed === "token_stale" && !lastGood) {
			lastGood = await loadLastAgyQuota(lastAgyQuotaFile());
		}
		const reading =
			lapsed === "token_stale"
				? readingFor(lastGood, agyAccountId(auth))
				: null;
		return {
			...base,
			status: lapsed,
			statusDetail: lapsed === "token_stale" ? STALE_DETAIL : EXPIRED_DETAIL,
			windows: reading ? staleAgyWindows(reading.windows) : [],
			fetchedAt: reading?.fetchedAt ?? base.fetchedAt,
		};
	};
	const lapsed = auth ? classifyAgyToken(auth) : "live";
	if (lapsed !== "live") return [await lapsedAccount(lapsed)];
	try {
		let lastStatus = 0;
		for (const baseUrl of BASE_URLS) {
			const response = await fetch(
				`${baseUrl}/v1internal:retrieveUserQuotaSummary`,
				{
					method: "POST",
					headers: {
						Authorization: `Bearer ${accessToken}`,
						"Content-Type": "application/json",
						"User-Agent": "antigravity",
					},
					body: "{}",
					signal: AbortSignal.timeout(FETCH_TIMEOUT_MS),
				},
			);
			lastStatus = response.status;
			if (response.status === 401 || response.status === 403) {
				return [
					await lapsedAccount(
						auth?.token?.refresh_token ? "token_stale" : "token_expired",
					),
				];
			}
			if (!response.ok) continue;
			const windows = mapAgyQuotaWindows(await response.json());
			if (windows.length > 0) {
				lastGood = {
					windows,
					fetchedAt: base.fetchedAt,
					account: agyAccountId(auth),
				};
				persistLastGood();
				return [{ ...base, status: "ok", statusDetail: null, windows }];
			}
		}
		throw new Error(`Usage endpoint returned ${lastStatus || "no data"}.`);
	} catch (error) {
		return [
			{
				...base,
				status: "unavailable",
				statusDetail:
					error instanceof Error ? error.message : "Failed to fetch usage.",
				windows: [],
			},
		];
	}
}
