import { setBadgeCount } from "./dock-icon";

export type DockBadgeSource = "messages" | "mail";

/** The dock badge shows the app's own count plus Messages and Mail. */
export function createDockBadge(apply: (count: number, dot: boolean) => void) {
	let base = { count: 0, dot: false };
	const sources = new Map<DockBadgeSource, { count: number; dot: boolean }>();
	const flush = () => {
		let count = base.count;
		let dot = base.dot;
		for (const source of sources.values()) {
			count += source.count;
			dot ||= source.dot;
		}
		apply(count, dot);
	};
	return {
		setBase(count: number, dot = false) {
			base = { count, dot };
			flush();
		},
		setSource(source: DockBadgeSource, count: number, dot: boolean) {
			sources.set(source, { count, dot });
			flush();
		},
	};
}

export const dockBadge = createDockBadge(setBadgeCount);
