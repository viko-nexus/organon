/*
 * Adapted from Ferdium's NotificationsHandler (src/webview/notifications.ts),
 * https://github.com/ferdium/ferdium-app, Apache-2.0.
 * Changes for Organon: numeric ids, trimmed text, and a cap on the clicks it
 * waits for, so notifications nobody clicks do not pile up.
 */

import { MESSAGES_CHANNELS } from "shared/messages/channels";

const MAX_TITLE = 200;
const MAX_BODY = 1000;

export interface GuestNotification {
	id: number;
	title: string;
	body: string;
}

export function createNotificationsHandler(
	sendToHost: (channel: string, payload: GuestNotification) => void,
	maxPending = 100,
) {
	let nextId = 0;
	const pending = new Map<number, (clicked: boolean) => void>();

	return {
		display(title: unknown, options: unknown): Promise<boolean> {
			nextId += 1;
			const id = nextId;
			const body =
				typeof options === "object" && options !== null
					? (options as { body?: unknown }).body
					: undefined;
			sendToHost(MESSAGES_CHANNELS.notification, {
				id,
				title: String(title ?? "").slice(0, MAX_TITLE),
				body: String(body ?? "").slice(0, MAX_BODY),
			});
			return new Promise<boolean>((resolve) => {
				pending.set(id, resolve);
				if (pending.size > maxPending) {
					const oldest = pending.keys().next().value;
					if (oldest !== undefined) pending.delete(oldest);
				}
			});
		},
		clicked(id: number): void {
			pending.get(id)?.(true);
			pending.delete(id);
		},
		pendingCount: () => pending.size,
	};
}
