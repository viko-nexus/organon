import type { ChatPaneData } from "../../../../types";
import { freshChatAgent } from "../../../../utils/freshChatAgent";

export function forkedChatPaneData(
	source: ChatPaneData,
	fork: { sessionId: string; terminalId: string },
): ChatPaneData {
	const { agent, chatModelId, chatEffortId, chatModeId, chatTitle } = source;
	return {
		terminalId: fork.terminalId,
		sessionId: fork.sessionId,
		...(agent ? { agent: freshChatAgent(agent) } : {}),
		...(chatModelId ? { chatModelId } : {}),
		...(chatEffortId ? { chatEffortId } : {}),
		...(chatModeId ? { chatModeId } : {}),
		...(chatTitle ? { chatTitle } : {}),
	};
}
