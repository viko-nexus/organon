const STORAGE_KEY = "chatDefaultAgent";

/** The provider (preset id) new chats start with, set on the Providers page; unset means last used. */
export function readDefaultChatAgent(): string | undefined {
	try {
		return window.localStorage.getItem(STORAGE_KEY) ?? undefined;
	} catch {
		return undefined;
	}
}

export function saveDefaultChatAgent(presetId: string | null): void {
	try {
		if (presetId) window.localStorage.setItem(STORAGE_KEY, presetId);
		else window.localStorage.removeItem(STORAGE_KEY);
	} catch {}
}
