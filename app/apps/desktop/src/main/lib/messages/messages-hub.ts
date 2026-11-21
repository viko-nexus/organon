import { EventEmitter } from "node:events";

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
	let total = 0;

	const setTotal = (next: number) => {
		if (next === total) return;
		total = next;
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
				setTotal(0);
			}
			return true;
		},
		ownerId: () => owner,
		reportUnread(windowId: number, next: number): void {
			if (windowId === owner) setTotal(next);
		},
		unread: () => total,
		onUnreadChanged(listener: (total: number) => void): () => void {
			events.on("unread", listener);
			return () => events.off("unread", listener);
		},
	};
}
