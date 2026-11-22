import { EventEmitter } from "node:events";
import { app, BrowserWindow } from "electron";
import { dockBadge } from "main/lib/dock-badge";
import type { MessagesBadgeState } from "shared/messages/unread";
import { createMessagesHub } from "./messages-hub";
import { createReturnTracker } from "./return-tracker";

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
	| { type: "unread"; total: MessagesBadgeState }
	| { type: "returned" }
	| { type: "pressure" };

export const messagesEvents = new EventEmitter();
messagesHub.onUnreadChanged((total) =>
	messagesEvents.emit("event", {
		type: "unread",
		total,
	} satisfies MessagesEvent),
);

const RETURN_AWAY_MS = 60_000;

/** Tells the Messages runtime when the owner comes back to Organon. */
export function watchMessagesReturns(): void {
	const tracker = createReturnTracker(RETURN_AWAY_MS);
	app.on("browser-window-blur", () => tracker.blur(Date.now()));
	app.on("browser-window-focus", () => {
		if (tracker.focus(Date.now())) {
			messagesEvents.emit("event", {
				type: "returned",
			} satisfies MessagesEvent);
		}
	});
}
