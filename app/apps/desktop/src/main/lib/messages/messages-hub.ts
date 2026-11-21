import { EventEmitter } from "node:events";
import type { MessagesBadgeState } from "shared/messages/unread";

const NONE: MessagesBadgeState = { count: 0, dot: false };

/**
 * Only one window runs the Messages webviews, so a service is never loaded
 * twice and a message never notifies twice. That window reports the unread
 * total; every window reads it from here.
 */
export function createMessagesHub(options: {
	isWindowAlive: (windowId: number) => boolean;
}) {
	const events = new EventEmitter();
	let owner: number | null = null;
	let total = NONE;

	const setTotal = (next: MessagesBadgeState) => {
		if (next.count === total.count && next.dot === total.dot) return;
		total = { count: next.count, dot: next.dot };
		events.emit("unread", total);
	};

	return {
		claim(windowId: number): boolean {
			if (
				owner !== null &&
				owner !== windowId &&
				options.isWindowAlive(owner)
			) {
				return false;
			}
			if (owner !== windowId) {
				owner = windowId;
				setTotal(NONE);
			}
			return true;
		},
		ownerId: () => owner,
		reportUnread(windowId: number, next: MessagesBadgeState): void {
			if (windowId === owner) setTotal(next);
		},
		unread: () => total,
		onUnreadChanged(listener: (total: MessagesBadgeState) => void): () => void {
			events.on("unread", listener);
			return () => events.off("unread", listener);
		},
	};
}
