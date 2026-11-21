/** IPC between a Messages webview and the app window that hosts it. */
export const MESSAGES_CHANNELS = {
	ready: "messages-ready",
	poll: "messages-poll",
	badge: "messages-badge",
	avatar: "messages-avatar",
	notification: "messages-notification",
	notificationClick: "messages-notification-click",
} as const;
