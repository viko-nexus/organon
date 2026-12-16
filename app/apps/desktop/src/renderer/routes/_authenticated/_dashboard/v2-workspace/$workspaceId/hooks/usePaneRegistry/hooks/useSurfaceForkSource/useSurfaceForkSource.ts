import { acpHarnessForPreset } from "@organon/chat/core";
import { useTerminalAgentBinding } from "renderer/hooks/host-service/useTerminalAgentBindings";
import { useWorkspaceHostUrl } from "renderer/hooks/host-service/useWorkspaceHostUrl";
import { useV2AgentConfigs } from "renderer/hooks/useV2AgentConfigs";
import { useAgentProfiles } from "renderer/routes/_authenticated/hooks/useAgentProfiles";
import type { ChatPaneData, TerminalPaneData } from "../../../../types";
import type { SurfaceForkSource } from "../useSurfaceFork";

// codex-acp refuses session/load while the Codex CLI holds the session open.
const LOCKED_WHILE_CLI_RUNS = new Set(["codex"]);

export type AgentPane =
	| { kind: "terminal"; data: TerminalPaneData }
	| { kind: "chat"; data: ChatPaneData };

export function useSurfaceForkSource(
	workspaceId: string,
	pane: AgentPane,
): SurfaceForkSource | null {
	const binding = useTerminalAgentBinding(workspaceId, pane.data.terminalId);
	const hostUrl = useWorkspaceHostUrl(workspaceId);
	const { data: configs = [] } = useV2AgentConfigs(hostUrl);
	const { data: profiles } = useAgentProfiles(hostUrl).list;

	if (pane.kind === "chat") {
		const { agent, agentProfileId } = pane.data;
		if (!agent?.sessionId) return null;
		// A terminal would run the chat without its agent's rules.
		const profile = profiles?.agents.find(({ id }) => id === agentProfileId);
		if (agentProfileId && (!profiles || profile?.rules)) return null;
		const forks = (entry: (typeof configs)[number]) =>
			entry.presetId === agent.id && !!entry.forkArgs?.length;
		const config =
			configs.find((entry) => entry.id === agent.configId && forks(entry)) ??
			configs.find(forks);
		if (!config) return null;
		return {
			into: "cli",
			configId: config.id,
			harnessSessionId: agent.sessionId,
		};
	}

	if (
		!binding?.agentSessionId ||
		binding.endedAt ||
		LOCKED_WHILE_CLI_RUNS.has(binding.agentId) ||
		!acpHarnessForPreset(binding.agentId)
	) {
		return null;
	}
	return {
		into: "chat",
		presetId: binding.agentId,
		harnessSessionId: binding.agentSessionId,
	};
}
