import { useLinkBrowserStore } from "renderer/stores/link-browser";
import type { MessagesInstanceKey } from "shared/messages/catalog";

/** Shows an account's page, in front of any link tab opened from Messages. */
export function showMessagesService(
	key: MessagesInstanceKey,
	visit: (key: MessagesInstanceKey) => void,
): void {
	useLinkBrowserStore.getState().showTab("messages", null);
	visit(key);
}
