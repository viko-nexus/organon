import type { ChatPaneData } from "../../types";

/** The agent a new chat from `agent` runs: the same agent and config, no session yet. */
export function freshChatAgent(
	agent: ChatPaneData["agent"],
): ChatPaneData["agent"] {
	if (!agent) return undefined;
	return {
		id: agent.id,
		...(agent.configId ? { configId: agent.configId } : {}),
	};
}
