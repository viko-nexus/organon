import {
	type Pane,
	removePaneFromLayout,
	type Tab,
	type WorkspaceState,
} from "@organon/panes";
import type { BrowserPaneData, PaneViewerData } from "../../../../types";

function isIncognito(pane: Pane<PaneViewerData>): boolean {
	return (
		pane.kind === "browser" && (pane.data as BrowserPaneData).incognito === true
	);
}

/** Pages were removed on 2026-12-24; a layout saved before still names their panes. */
const RETIRED_PANE_KINDS = new Set(["page", "pages-list"]);

function isRetired(pane: Pane<PaneViewerData>): boolean {
	return RETIRED_PANE_KINDS.has(pane.kind);
}

type PaneFilter = (pane: Pane<PaneViewerData>) => boolean;

function withoutPanesInTab(
	tab: Tab<PaneViewerData>,
	drop: PaneFilter,
): Tab<PaneViewerData> | null {
	const removed = Object.values(tab.panes).filter(drop);
	if (removed.length === 0) return tab;
	let layout: Tab<PaneViewerData>["layout"] | null = tab.layout;
	for (const pane of removed) {
		layout = layout ? removePaneFromLayout(layout, pane.id) : null;
	}
	const panes = Object.fromEntries(
		Object.entries(tab.panes).filter(([, pane]) => !drop(pane)),
	);
	const remaining = Object.keys(panes);
	if (!layout || remaining.length === 0) return null;
	const activePaneId =
		tab.activePaneId && panes[tab.activePaneId]
			? tab.activePaneId
			: (remaining[0] ?? null);
	return { ...tab, layout, panes, activePaneId };
}

function withoutPanes(
	state: WorkspaceState<PaneViewerData>,
	drop: PaneFilter,
): WorkspaceState<PaneViewerData> {
	let changed = false;
	const tabs: Tab<PaneViewerData>[] = [];
	for (const tab of state.tabs) {
		const kept = withoutPanesInTab(tab, drop);
		if (kept !== tab) changed = true;
		if (kept) tabs.push(kept);
	}
	if (!changed) return state;
	const activeIndex = state.tabs.findIndex((t) => t.id === state.activeTabId);
	const activeTabId = tabs.some((t) => t.id === state.activeTabId)
		? state.activeTabId
		: (state.tabs
				.slice(0, Math.max(activeIndex, 0))
				.reverse()
				.concat(state.tabs.slice(activeIndex + 1))
				.find((t) => tabs.some((kept) => kept.id === t.id))?.id ?? null);
	return { ...state, tabs, activeTabId };
}

/**
 * The layout as it is saved to disk: an incognito pane stays in memory only,
 * so it is left out, and a tab it leaves empty goes with it.
 */
export function withoutIncognitoPanes(
	state: WorkspaceState<PaneViewerData>,
): WorkspaceState<PaneViewerData> {
	return withoutPanes(state, isIncognito);
}

/**
 * Incognito panes in `previous` that `next` no longer has. They never reach
 * the saved layout, so the browser lifecycle, which watches only saved
 * layouts, cannot see them close.
 */
export function removedIncognitoPaneIds(
	previous: WorkspaceState<PaneViewerData>,
	next: WorkspaceState<PaneViewerData>,
): string[] {
	const kept = new Set(next.tabs.flatMap((tab) => Object.keys(tab.panes)));
	return previous.tabs.flatMap((tab) =>
		Object.values(tab.panes)
			.filter((pane) => isIncognito(pane) && !kept.has(pane.id))
			.map((pane) => pane.id),
	);
}

/**
 * The layout as it is loaded: panes of a removed kind are dropped, so an old
 * layout opens without "Unknown pane" tabs.
 */
export function withoutRetiredPanes(
	state: WorkspaceState<PaneViewerData>,
): WorkspaceState<PaneViewerData> {
	return withoutPanes(state, isRetired);
}
