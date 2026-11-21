import { setBadgeCount } from "./dock-icon";

/** The dock badge shows the app's own count plus unread Messages. */
export function createDockBadge(apply: (count: number, dot: boolean) => void) {
	let base = { count: 0, dot: false };
	let messages = 0;
	const flush = () => apply(base.count + messages, base.dot);
	return {
		setBase(count: number, dot = false) {
			base = { count, dot };
			flush();
		},
		setMessages(count: number) {
			messages = count;
			flush();
		},
	};
}

export const dockBadge = createDockBadge(setBadgeCount);
