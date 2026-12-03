const MAX_CHATS = 200;

/** Per chat, keyed by its pane's terminalId, which a provider or login switch keeps. Not saved. */
const leftByChat = new Map<string, Set<string>>();

/** The fallback keys a chat moved away from automatically while the app runs. */
export function leftFallbackKeys(chatId: string): ReadonlySet<string> {
	return leftByChat.get(chatId) ?? new Set();
}

export function markFallbackLeft(chatId: string, key: string): void {
	const keys = leftByChat.get(chatId) ?? new Set<string>();
	keys.add(key);
	// Re-insert so the chat that moved last is the last one dropped.
	leftByChat.delete(chatId);
	leftByChat.set(chatId, keys);
	const oldest = leftByChat.keys().next().value;
	if (leftByChat.size > MAX_CHATS && oldest !== undefined) {
		leftByChat.delete(oldest);
	}
}
