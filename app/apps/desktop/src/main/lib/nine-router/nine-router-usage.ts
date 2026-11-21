import {
	type NineRouterUsageResult,
	parseNineRouterConnections,
	parseNineRouterUsage,
} from "shared/nine-router/usage";

export type {
	NineRouterAccountUsage,
	NineRouterUsageResult,
} from "shared/nine-router/usage";

/** Quota is read at most this often, like the other providers' quota. */
const CACHE_MS = 5 * 60_000;
const REQUEST_TIMEOUT_MS = 15_000;

interface Reply {
	status: number;
	body: unknown;
	cookie: string | null;
}

function errorText(body: unknown): string | null {
	const error = (body as { error?: unknown } | null)?.error;
	return typeof error === "string" ? error : null;
}

/** 401 from the dashboard login guard, not from an account's own provider. */
function needsLogin(reply: Reply): boolean {
	if (reply.status >= 300 && reply.status < 400) return true;
	return (
		reply.status === 401 &&
		!errorText(reply.body)?.startsWith("Credential refresh failed")
	);
}

export function createNineRouterUsageReader(options: {
	fetch: (url: string, init?: RequestInit) => Promise<Response>;
	/** The password saved for this address only, or null. */
	password: (serverUrl: string) => Promise<string | null>;
	/** The dashboard session an SSO (Google) sign-in left for this address. */
	sessionCookie?: (serverUrl: string) => Promise<string | null>;
	/**
	 * Renews an ended SSO session without the owner, when the address was
	 * signed in to with SSO before ("unavailable" when it was not).
	 */
	renewSession?: (
		serverUrl: string,
	) => Promise<"renewed" | "failed" | "unavailable">;
	now?: () => number;
}) {
	const now = options.now ?? Date.now;
	let serverUrl = "";
	let cookie: string | null = null;
	let rejectedPassword: string | null = null;
	let lockedUntil = 0;
	// A quiet renewal that failed is not tried again on every poll.
	let ssoFailed = false;
	let cached: Extract<NineRouterUsageResult, { state: "ok" }> | null = null;

	async function request(
		path: string,
		init: { method?: string; body?: unknown } = {},
	): Promise<Reply> {
		const headers: Record<string, string> = {};
		if (cookie) headers.cookie = cookie;
		if (init.body !== undefined) headers["content-type"] = "application/json";
		const response = await options.fetch(`${serverUrl}${path}`, {
			method: init.method ?? "GET",
			headers,
			body: init.body === undefined ? undefined : JSON.stringify(init.body),
			redirect: "manual",
			signal: AbortSignal.timeout(REQUEST_TIMEOUT_MS),
		});
		const body = await response.json().catch(() => null);
		const session = response.headers
			.getSetCookie()
			.find((value) => value.startsWith("auth_token="));
		return {
			status: response.status,
			body,
			cookie: session ? (session.split(";")[0] ?? null) : null,
		};
	}

	function lockout(): NineRouterUsageResult | null {
		const waitMs = lockedUntil - now();
		return waitMs > 0
			? { state: "locked", retryAfterSeconds: Math.ceil(waitMs / 1000) }
			: null;
	}

	/** Logs in with the saved password; returns a result only on failure. */
	async function login(): Promise<NineRouterUsageResult | null> {
		const locked = lockout();
		if (locked) return locked;
		const password = await options.password(serverUrl);
		if (!password) return { state: "no_password" };
		if (password === rejectedPassword) return { state: "wrong_password" };
		const reply = await request("/api/auth/login", {
			method: "POST",
			body: { password },
		});
		if (reply.status === 200 && reply.cookie) {
			cookie = reply.cookie;
			return null;
		}
		if (reply.status === 401) {
			rejectedPassword = password;
			return { state: "wrong_password" };
		}
		if (reply.status === 429) {
			const seconds = Number(
				(reply.body as { retryAfter?: unknown } | null)?.retryAfter,
			);
			lockedUntil = now() + (Number.isFinite(seconds) ? seconds : 60) * 1000;
			return lockout();
		}
		const message = errorText(reply.body) ?? `HTTP ${reply.status}`;
		return reply.status === 403
			? { state: "login_refused", message }
			: { state: "unreachable", message };
	}

	async function renewSso(): Promise<"renewed" | "failed" | "unavailable"> {
		if (!options.renewSession) return "unavailable";
		if (ssoFailed) return "failed";
		const result = await options.renewSession(serverUrl);
		if (result === "failed") ssoFailed = true;
		return result;
	}

	async function readAccounts(): Promise<NineRouterUsageResult> {
		if (!cookie && options.sessionCookie) {
			cookie = await options.sessionCookie(serverUrl);
		}
		let list = await request("/api/providers");
		if (needsLogin(list)) {
			cookie = null;
			const sso = await renewSso();
			if (sso === "renewed") {
				cookie = (await options.sessionCookie?.(serverUrl)) ?? null;
				list = await request("/api/providers");
			}
			if (needsLogin(list)) {
				cookie = null;
				const failed = await login();
				if (failed) {
					return failed.state === "no_password" && sso === "failed"
						? { state: "signed_out" }
						: failed;
				}
				list = await request("/api/providers");
				if (needsLogin(list)) {
					return { state: "login_refused", message: "Dashboard login refused" };
				}
			}
		}
		if (list.status !== 200) {
			return {
				state: "unreachable",
				message: errorText(list.body) ?? `HTTP ${list.status}`,
			};
		}
		const accounts = await Promise.all(
			parseNineRouterConnections(list.body).map(async (connection) => {
				try {
					const reply = await request(
						`/api/usage/${encodeURIComponent(connection.id)}`,
					);
					return { ...connection, ...parseNineRouterUsage(reply.body) };
				} catch (error) {
					return {
						...connection,
						plan: null,
						windows: [],
						message: error instanceof Error ? error.message : String(error),
					};
				}
			}),
		);
		return { state: "ok", accounts, readAt: now() };
	}

	function reset() {
		cookie = null;
		rejectedPassword = null;
		lockedUntil = 0;
		ssoFailed = false;
		cached = null;
	}

	return {
		async read(input: { serverUrl: string; force?: boolean }) {
			// A session, a rejected password and a lockout belong to one server.
			if (input.serverUrl !== serverUrl) {
				reset();
				serverUrl = input.serverUrl;
			}
			if (cached && !input.force && now() - cached.readAt < CACHE_MS) {
				return cached;
			}
			let result: NineRouterUsageResult;
			try {
				result = await readAccounts();
			} catch (error) {
				result = {
					state: "unreachable",
					message: error instanceof Error ? error.message : String(error),
				};
			}
			cached = result.state === "ok" ? result : null;
			return result;
		},

		/** Forget the session and past failures after the settings change. */
		reset,
	};
}
