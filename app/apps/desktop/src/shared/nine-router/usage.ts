/**
 * Reading quota from a 9Router server's dashboard API (v0.5.104):
 * GET /api/providers lists the logged-in accounts ("connections") without
 * their secrets, and GET /api/usage/:connectionId asks that account's
 * provider for its quota. Both sit behind the dashboard login.
 */

import { PROVIDER_KEY_ENV } from "@organon/shared/provider-key";

export interface NineRouterConnection {
	id: string;
	/** 9Router's provider id, e.g. "claude", "glm", "codex". */
	provider: string;
	providerLabel: string;
	/** The account: its email, else the name given in 9Router. */
	label: string;
}

export interface NineRouterUsageWindow {
	id: string;
	label: string;
	usedPercent: number;
	/** ISO time the window resets, when the provider says. */
	resetsAt: string | null;
}

export interface NineRouterConnectionUsage {
	plan: string | null;
	windows: NineRouterUsageWindow[];
	/** 9Router's note when it has no quota to show for the account. */
	message: string | null;
}

const PROVIDER_LABELS: Record<string, string> = {
	claude: "Claude Code",
	codex: "OpenAI Codex",
	glm: "Zai GLM",
	"glm-cn": "Zai GLM (China)",
	"gemini-cli": "Gemini CLI",
	antigravity: "Antigravity",
	github: "GitHub Copilot",
	cursor: "Cursor",
	kiro: "Kiro",
};

function text(value: unknown): string | null {
	return typeof value === "string" && value.trim() ? value.trim() : null;
}

function record(value: unknown): Record<string, unknown> | null {
	return typeof value === "object" && value !== null && !Array.isArray(value)
		? (value as Record<string, unknown>)
		: null;
}

export function parseNineRouterConnections(
	body: unknown,
): NineRouterConnection[] {
	const list = record(body)?.connections;
	if (!Array.isArray(list)) return [];
	const connections: NineRouterConnection[] = [];
	for (const item of list) {
		const entry = record(item);
		const id = text(entry?.id);
		const provider = text(entry?.provider);
		if (!entry || !id || !provider || entry.isActive === false) continue;
		connections.push({
			id,
			provider,
			providerLabel: PROVIDER_LABELS[provider] ?? provider,
			label:
				text(entry.email) ??
				text(entry.displayName) ??
				text(entry.name) ??
				provider,
		});
	}
	return connections;
}

function windowLabel(key: string): string {
	return key.charAt(0).toUpperCase() + key.slice(1);
}

function usedPercent(quota: Record<string, unknown>): number | null {
	const used = Number(quota.used);
	if (!Number.isFinite(used)) return null;
	const total = Number(quota.total);
	const percent =
		Number.isFinite(total) && total > 0 && total !== 100
			? (used / total) * 100
			: used;
	return Math.max(0, Math.round(percent));
}

export function parseNineRouterUsage(body: unknown): NineRouterConnectionUsage {
	const data = record(body);
	const windows: NineRouterUsageWindow[] = [];
	for (const [key, value] of Object.entries(record(data?.quotas) ?? {})) {
		const quota = record(value);
		if (!quota || quota.unlimited === true) continue;
		const percent = usedPercent(quota);
		if (percent === null) continue;
		windows.push({
			id: key,
			label: windowLabel(key),
			usedPercent: percent,
			resetsAt: text(quota.resetAt),
		});
	}
	return {
		plan: text(data?.plan),
		windows,
		message:
			windows.length > 0 ? null : (text(data?.message) ?? text(data?.error)),
	};
}

/** An http(s) address without its trailing slash, or null. */
export function normalizeNineRouterServerUrl(raw: string): string | null {
	const value = raw.trim();
	if (!/^https?:\/\//i.test(value)) return null;
	try {
		const url = new URL(value);
		return `${url.origin}${url.pathname.replace(/\/+$/, "")}`;
	} catch {
		return null;
	}
}

/**
 * The 9Router server the "9Router" agent sends Claude Code to, from the
 * ANTHROPIC_BASE_URL in its command.
 */
export function nineRouterAgentServerUrl(
	configs: ReadonlyArray<{ label: string; env: Record<string, string> }>,
): string | null {
	for (const config of configs) {
		if (!/9\s*router/i.test(config.label) || config.env[PROVIDER_KEY_ENV])
			continue;
		const url = normalizeNineRouterServerUrl(
			config.env.ANTHROPIC_BASE_URL ?? "",
		);
		if (url) return url;
	}
	return null;
}

export function nineRouterDashboardUrl(serverUrl: string): string {
	return `${serverUrl}/dashboard`;
}

export type NineRouterAccountUsage = NineRouterConnection &
	NineRouterConnectionUsage;

export type NineRouterUsageResult =
	| { state: "ok"; accounts: NineRouterAccountUsage[]; readAt: number }
	/** The server needs a dashboard login and no password is saved. */
	| { state: "no_password" }
	/** The SSO session ended and could not be renewed without the owner. */
	| { state: "signed_out" }
	| { state: "wrong_password" }
	/** 9Router locked logins after failed attempts. */
	| { state: "locked"; retryAfterSeconds: number }
	/** The server refused a password login (SSO only, or a default password). */
	| { state: "login_refused"; message: string }
	| { state: "unreachable"; message: string };

/**
 * How a 9Router dashboard lets people in, from its public GET /api/auth/status.
 * Only OIDC (for example Google) is offered: its start address is known.
 */
export function parseNineRouterAuthStatus(body: unknown): {
	sso: boolean;
	ssoLabel: string | null;
} {
	const data = record(body);
	const sso =
		!!data &&
		data.authMode !== "password" &&
		(text(data.ssoType) ?? "oidc") === "oidc" &&
		data.oidcConfigured === true;
	return { sso, ssoLabel: sso ? text(data?.oidcLoginLabel) : null };
}
