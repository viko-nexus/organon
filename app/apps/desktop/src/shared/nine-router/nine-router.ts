import { getPresetById } from "@organon/shared/host-agent-presets";
import { normalizeNineRouterServerUrl } from "./usage";

/**
 * 9Router (github.com/decolua/9router) is a local proxy that sends Claude
 * Code's requests to the accounts the owner logs in to in its dashboard.
 * Organon starts it on this Mac only, never on the network.
 */
export const NINE_ROUTER_PORT = 20128;
export const NINE_ROUTER_URL = `http://127.0.0.1:${NINE_ROUTER_PORT}`;
export const NINE_ROUTER_DASHBOARD_URL = `${NINE_ROUTER_URL}/dashboard`;
export const NINE_ROUTER_ARGS = [
	"--no-browser",
	"--skip-update",
	"--host",
	"127.0.0.1",
	"--port",
	String(NINE_ROUTER_PORT),
];

export interface NineRouterSettings {
	/** Start 9Router when Organon opens, if it is installed. */
	autoStart: boolean;
	/** The 9Router provider was added once; a removed one is not added again. */
	providerAdded: boolean;
	/**
	 * The 9Router server Usage reads, when the owner chose one. Null follows
	 * the 9Router agent's address, else this Mac's 9Router.
	 */
	serverUrl: string | null;
	/** Servers signed in to with their SSO (Google), whose session Organon renews. */
	ssoServerUrls: string[];
}

export const DEFAULT_NINE_ROUTER_SETTINGS: NineRouterSettings = Object.freeze({
	autoStart: true,
	providerAdded: false,
	serverUrl: null,
	ssoServerUrls: [],
});

export function normalizeNineRouterSettings(raw: unknown): NineRouterSettings {
	const value = (raw ?? {}) as Partial<
		Record<keyof NineRouterSettings, unknown>
	>;
	return {
		autoStart:
			typeof value.autoStart === "boolean"
				? value.autoStart
				: DEFAULT_NINE_ROUTER_SETTINGS.autoStart,
		providerAdded: value.providerAdded === true,
		serverUrl: chosenServerUrl(value.serverUrl),
		ssoServerUrls: Array.isArray(value.ssoServerUrls)
			? [
					...new Set(
						value.ssoServerUrls.flatMap((raw) => {
							const url =
								typeof raw === "string"
									? normalizeNineRouterServerUrl(raw)
									: null;
							return url ? [url] : [];
						}),
					),
				]
			: [],
	};
}

/** A chosen address; this Mac's own is the same as none chosen. */
export function chosenServerUrl(raw: unknown): string | null {
	const url =
		typeof raw === "string" ? normalizeNineRouterServerUrl(raw) : null;
	return url && url !== NINE_ROUTER_URL ? url : null;
}

export function resolveNineRouterServerUrl(
	saved: string | null,
	agentUrl: string | null,
): { url: string; source: "saved" | "agent" | "local" } {
	if (saved) return { url: saved, source: "saved" };
	if (agentUrl) return { url: agentUrl, source: "agent" };
	return { url: NINE_ROUTER_URL, source: "local" };
}

/**
 * The 9Router provider: Claude Code, launched as the Claude provider is,
 * pointed at 9Router. The token is a placeholder, so Claude Code does not send
 * the owner's own Claude login to 9Router.
 */
export function nineRouterProviderConfig() {
	const claude = getPresetById("claude");
	if (!claude) throw new Error("The Claude preset is missing");
	return {
		presetId: "claude",
		label: "9Router",
		command: claude.command,
		args: claude.args,
		promptTransport: claude.promptTransport,
		promptArgs: claude.promptArgs,
		resumeArgs: claude.resumeArgs,
		forkArgs: claude.forkArgs,
		env: {
			ANTHROPIC_BASE_URL: NINE_ROUTER_URL,
			ANTHROPIC_AUTH_TOKEN: "9router",
		},
	};
}

export function isNineRouterProvider(config: {
	env: Record<string, string>;
}): boolean {
	return config.env.ANTHROPIC_BASE_URL === NINE_ROUTER_URL;
}
