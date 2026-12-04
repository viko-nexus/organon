import type { UserContent } from "@organon/chat/protocol";
import type { ChatPaneData } from "renderer/routes/_authenticated/_dashboard/v2-workspace/$workspaceId/types";
import { restartedChatPaneData } from "../restartedChatPaneData";

/** Pane data lives in localStorage: keep the chain of earlier chats short. */
export const MAX_EARLIER_CHATS = 10;

/**
 * The same pane on another provider. With a conversation behind it, the old
 * chat joins `earlierChats` (shown read-only above the new one) and the new
 * agent's first prompt carries the handoff as a hidden part, under a short
 * visible note.
 */
export function switchedChatPaneData(
	current: ChatPaneData,
	target: {
		presetId: string;
		configId?: string;
		providerEntryKey?: string;
		model: { id: string } | null;
		modeId: string | undefined;
		handoffPrompt: string | null;
		fromLabel: string;
		note: string;
		queued?: UserContent[][];
	},
): ChatPaneData {
	const carries = target.handoffPrompt !== null && current.sessionId !== null;
	const earlierChats =
		carries && current.sessionId
			? [
					...(current.earlierChats ?? []),
					{ sessionId: current.sessionId, label: target.fromLabel },
				].slice(-MAX_EARLIER_CHATS)
			: current.earlierChats;
	return restartedChatPaneData(current, {
		...(current.chatTitle ? { chatTitle: current.chatTitle } : {}),
		agent: {
			id: target.presetId,
			...(target.configId ? { configId: target.configId } : {}),
		},
		...(target.providerEntryKey
			? { providerEntryKey: target.providerEntryKey }
			: {}),
		...(target.model ? { chatModelId: target.model.id } : {}),
		...(target.modeId ? { chatModeId: target.modeId } : {}),
		...(earlierChats ? { earlierChats } : {}),
		...(target.handoffPrompt || target.queued?.length
			? {
					queuedPrompts: [
						...(target.handoffPrompt
							? [
									[
										{ type: "text" as const, text: target.note },
										{
											type: "text" as const,
											text: target.handoffPrompt,
											hidden: true,
										},
									],
								]
							: []),
						...(target.queued ?? []),
					],
				}
			: {}),
	});
}
