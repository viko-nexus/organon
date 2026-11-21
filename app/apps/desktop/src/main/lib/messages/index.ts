import { EventEmitter } from "node:events";
import { BrowserWindow } from "electron";
import { dockBadge } from "main/lib/dock-badge";
import type { MessagesBadgeState } from "shared/messages/unread";
import { createMessagesHub } from "./messages-hub";

export {
	readMessagesAvatars,
	saveMessagesAvatar,
} from "./messages-avatar";
export {
	cleanMessagesSessionCache,
	clearMessagesSession,
	initMessagesSessions,
	messagesStorage,
	prepareMessagesSession,
} from "./messages-sessions";
export { showMessagesNotification } from "./show-messages-notification";

export const messagesHub = createMessagesHub({
	isWindowAlive: (windowId) => {
		const window = BrowserWindow.fromId(windowId);
		return window !== null && !window.isDestroyed();
	},
});
messagesHub.onUnreadChanged((total) =>
	dockBadge.setSource("messages", total.count, total.dot),
);

export type MessagesEvent =
	| { type: "settings" }
	| { type: "open"; key: string; notificationId: number | null }
	| { type: "unread"; total: MessagesBadgeState };

export const messagesEvents = new EventEmitter();
messagesHub.onUnreadChanged((total) =>
	messagesEvents.emit("event", {
		type: "unread",
		total,
	} satisfies MessagesEvent),
);
