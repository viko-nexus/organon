/** One agent conversation, whichever chat session the host runs it in now. */
export function chatConversationKey(
	presetId: string | undefined,
	harnessSessionId: string | null | undefined,
): string | null {
	return presetId && harnessSessionId
		? `${presetId}:${harnessSessionId}`
		: null;
}
