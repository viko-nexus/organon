import type { ChatPaneData } from "../../types";

/** One agent conversation, whichever chat session the host runs it in now. */
export function chatConversationKey(
	presetId: string | undefined,
	harnessSessionId: string | null | undefined,
): string | null {
	return presetId && harnessSessionId
		? `${presetId}:${harnessSessionId}`
		: null;
}

/** Two chat panes show the same chat: one session, or one agent conversation. */
export function isSameChat(
	a: Partial<ChatPaneData>,
	b: Partial<ChatPaneData>,
): boolean {
	if (a.sessionId && a.sessionId === b.sessionId) return true;
	const key = chatConversationKey(a.agent?.id, a.agent?.sessionId);
	return (
		key !== null && key === chatConversationKey(b.agent?.id, b.agent?.sessionId)
	);
}
