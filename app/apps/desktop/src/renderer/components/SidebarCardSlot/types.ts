import type { ReactNode } from "react";

/**
 * One candidate for the sidebar's single card slot. Card hooks return this
 * when they're eligible and `null` when they aren't; the slot picks the
 * highest-priority non-null entry and renders only that one.
 */
export interface SidebarCardEntry {
	/** Stable identity — drives the animation key and "did the winner change". */
	id: string;
	badge?: string;
	tone?: "default" | "warning";
	title: string;
	description?: string;
	actionLabel?: string;
	onAction?: () => void;
	onDismiss: () => void;
	onClick?: () => void;
	media?: ReactNode;
	className?: string;
	children?: ReactNode;
}
