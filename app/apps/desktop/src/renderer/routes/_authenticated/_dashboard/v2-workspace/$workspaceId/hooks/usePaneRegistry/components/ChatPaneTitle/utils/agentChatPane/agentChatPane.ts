import type { HostAgentConfig } from "@organon/host-service/settings";
import type { AgentProfile } from "renderer/routes/_authenticated/hooks/useAgentProfiles";
import type { ChatPaneData } from "../../../../../../types";

/**
 * A new chat for an agent: its provider's CLI and config, its model and effort. An agent with no
 * provider set, or one no longer on this host, runs on the current chat's provider.
 */
export function agentChatPane(
	profile: Pick<
		AgentProfile,
		"id" | "name" | "provider" | "model" | "reasoningEffort"
	>,
	configs: ReadonlyArray<Pick<HostAgentConfig, "id" | "presetId" | "parentId">>,
	fallback: { id: string; configId?: string },
): { titleOverride: string; data: ChatPaneData } {
	// A role is not a provider, even if its id was saved as one.
	const config = configs.find(
		(entry) => entry.id === profile.provider && !entry.parentId,
	);
	const agent = config
		? { id: config.presetId, configId: config.id }
		: fallback;
	const ownBrain = Boolean(config);
	return {
		titleOverride: profile.name,
		data: {
			terminalId: crypto.randomUUID(),
			sessionId: null,
			agent,
			agentProfileId: profile.id,
			...(ownBrain && profile.model ? { chatModelId: profile.model } : {}),
			...(ownBrain && profile.reasoningEffort
				? { chatEffortId: profile.reasoningEffort }
				: {}),
		},
	};
}
