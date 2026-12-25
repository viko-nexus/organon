import { resolveAgentLaunchPresetId } from "@organon/shared/agent-models";
import type { AgentSelectAgent } from "renderer/components/AgentSelect";
import { isCustomProvider } from "renderer/routes/_authenticated/settings/providers/components/ProviderList/utils/customProviders";
import {
	isNineRouterConfig,
	type ProviderEntry,
} from "renderer/routes/_authenticated/utils/providerEntries";

export interface AgentChoiceLine extends AgentSelectAgent {
	/** Its provider list key when it is one login of the agent, else the config id. */
	key: string;
	/** The login (`fallbackAccountKey`) it starts on, when the agent has more than one. */
	account?: string;
	/** The login's short name. */
	tabLabel?: string;
}

interface Config {
	id: string;
	label: string;
	iconId?: string | null;
	presetId: string;
	command: string;
	env?: Record<string, string>;
}

/**
 * The agents to pick from, one line per configuration, and with `entries` (the provider list)
 * one per login of an agent that has more than one, as the chat pane's tabs show them. A login
 * belongs to the configuration the provider list starts it on.
 */
export function agentChoices(
	configs: readonly Config[],
	entries: readonly ProviderEntry[] = [],
): AgentChoiceLine[] {
	const ownsLogins = new Set<string>();
	return configs.flatMap((config) => {
		const line: AgentChoiceLine = {
			key: config.id,
			id: config.id,
			label: config.label,
			// The user's icon override, else the preset's.
			iconId: config.iconId ?? config.presetId,
			presetId: config.presetId,
			launchPresetId: resolveAgentLaunchPresetId(
				config.presetId,
				config.command,
			),
		};
		if (
			ownsLogins.has(config.presetId) ||
			isNineRouterConfig(config) ||
			isCustomProvider(config)
		) {
			return [line];
		}
		ownsLogins.add(config.presetId);
		const logins = entries.filter(
			(entry) =>
				entry.launch?.presetId === config.presetId &&
				!entry.launch.configId &&
				entry.launch.account,
		);
		if (logins.length < 2) return [line];
		return logins.map((entry) => ({
			...line,
			key: entry.key,
			account: entry.launch?.account,
			tabLabel: entry.label.split(" · ")[1]?.split("@")[0],
		}));
	});
}
