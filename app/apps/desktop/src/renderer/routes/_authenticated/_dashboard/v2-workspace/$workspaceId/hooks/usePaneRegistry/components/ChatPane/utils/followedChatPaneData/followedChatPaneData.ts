import type { ChatMovedTo } from "@organon/chat/protocol";
import type {
	ChatMove,
	ChatPaneData,
} from "renderer/routes/_authenticated/_dashboard/v2-workspace/$workspaceId/types";
import { paneMoves, withMove } from "../chatMoves";
import { MAX_EARLIER_CHATS } from "../switchedChatPaneData";

/** The same pane on the chat the host moved its work to. */
export function followedChatPaneData(
	current: ChatPaneData,
	to: ChatMovedTo,
	move: ChatMove,
	now: number,
): ChatPaneData {
	const { chatModelId, chatEffortId, chatModeId, ...rest } = current;
	const sameAgent =
		current.agent?.id === to.agent && current.agent.configId === to.configId;
	return {
		...(sameAgent ? current : rest),
		sessionId: to.sessionId,
		agent: {
			id: to.agent,
			...(to.configId ? { configId: to.configId } : {}),
		},
		providerEntryKey: to.key,
		...(to.keepsHistory || !current.sessionId
			? {}
			: {
					earlierChats: [
						...(current.earlierChats ?? []),
						{ sessionId: current.sessionId, label: move.from },
					].slice(-MAX_EARLIER_CHATS),
				}),
		lastMove: move,
		moves: withMove(paneMoves(current), move, now),
	};
}
