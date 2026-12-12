import type { HostAgentConfig } from "@organon/host-service/settings";
import { getPresetById } from "@organon/shared/host-agent-presets";
import {
	PROVIDER_KEY_ENV,
	PROVIDER_KEY_PLACEHOLDER,
} from "@organon/shared/provider-key";

export interface CustomProviderInput {
	name: string;
	baseUrl: string;
	key: string;
	model: string;
}

/** Same rule as the host's `providers.saveKey`. */
const API_KEY = /^[A-Za-z0-9._~+/=:][A-Za-z0-9._~+/=:-]{0,1023}$/;
const LOCAL_HOSTS = new Set(["localhost", "127.0.0.1"]);

export type CustomProviderProblem = "name" | "url" | "insecure-url" | "key";

/** The first field that is wrong, or null. A key goes only to https, or to this Mac. */
export function customProviderProblem(
	input: CustomProviderInput,
): CustomProviderProblem | null {
	if (!input.name.trim()) return "name";
	let url: URL;
	try {
		url = new URL(input.baseUrl.trim());
	} catch {
		return "url";
	}
	if (url.protocol !== "https:" && url.protocol !== "http:") return "url";
	if (url.protocol === "http:" && !LOCAL_HOSTS.has(url.hostname))
		return "insecure-url";
	if (!API_KEY.test(input.key.trim())) return "key";
	return null;
}

/**
 * Claude Code pointed at an Anthropic-compatible endpoint, as the 9Router provider is. The
 * config names the keychain item, never the key; the placeholder token keeps Claude Code from
 * sending its own login there if no wrapper replaces it.
 */
export function customProviderConfig(
	input: CustomProviderInput,
	account: string,
) {
	const claude = getPresetById("claude");
	if (!claude) throw new Error("The Claude preset is missing");
	const model = input.model.trim();
	return {
		presetId: "claude",
		label: input.name.trim(),
		command: claude.command,
		args: claude.args,
		promptTransport: claude.promptTransport,
		promptArgs: claude.promptArgs,
		resumeArgs: claude.resumeArgs,
		forkArgs: claude.forkArgs,
		env: {
			ANTHROPIC_BASE_URL: input.baseUrl.trim().replace(/\/+$/, ""),
			ANTHROPIC_AUTH_TOKEN: PROVIDER_KEY_PLACEHOLDER,
			[PROVIDER_KEY_ENV]: account,
			...(model ? { ANTHROPIC_MODEL: model } : {}),
		},
	};
}

export function isCustomProvider(
	config: Pick<HostAgentConfig, "parentId" | "env">,
): boolean {
	return !config.parentId && Boolean(config.env[PROVIDER_KEY_ENV]);
}

export function providerAccount(config: Pick<HostAgentConfig, "env">): string {
	return config.env[PROVIDER_KEY_ENV] ?? "";
}
