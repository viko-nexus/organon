import { Notification } from "electron";

const MAX_LIVE = 50;
// A notification the garbage collector takes loses its click handler.
const live = new Set<Notification>();

export function showMessagesNotification(
	input: { title: string; subtitle?: string; body: string; silent: boolean },
	onClick: () => void,
): boolean {
	if (!Notification.isSupported()) return false;
	const notification = new Notification({
		title: input.title,
		subtitle: input.subtitle,
		body: input.body,
		silent: input.silent,
	});
	live.add(notification);
	if (live.size > MAX_LIVE) {
		const oldest = live.values().next().value;
		if (oldest) live.delete(oldest);
	}
	notification.on("click", () => {
		live.delete(notification);
		onClick();
	});
	notification.on("close", () => live.delete(notification));
	notification.show();
	return true;
}
