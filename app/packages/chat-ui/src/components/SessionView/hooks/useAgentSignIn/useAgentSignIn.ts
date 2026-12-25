import { useChatHost } from "@organon/chat-ui/ChatHost";
import type { AgentSignIn } from "@organon/chat-ui/Transcript/providers/TurnFailureActionsProvider";
import { useMemo } from "react";

const AGENTS: Record<string, { label: string; login: string }> = {
	claude: { label: "Claude", login: "claude auth login" },
	codex: { label: "Codex", login: "codex login" },
};

/** An agent that lost its login signs in again from a terminal on this machine. */
export function useAgentSignIn(presetId: string | undefined): {
	manualSignIn: boolean;
	openAgentSettings: () => void;
	agentSignIn: AgentSignIn | undefined;
} {
	const openAgentSettings = useChatHost().useOpenAgentSignIn();
	const agent = presetId ? AGENTS[presetId] : undefined;
	const agentSignIn = useMemo<AgentSignIn | undefined>(
		() =>
			agent
				? { label: agent.label, mode: "command", command: agent.login }
				: undefined,
		[agent],
	);
	return { manualSignIn: false, openAgentSettings, agentSignIn };
}
