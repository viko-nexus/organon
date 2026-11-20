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

function withoutIncognitoInTab(
	tab: Tab<PaneViewerData>,
): Tab<PaneViewerData> | null {
	const removed = Object.values(tab.panes).filter(isIncognito);
	if (removed.length === 0) return tab;
	let layout: Tab<PaneViewerData>["layout"] | null = tab.layout;
	for (const pane of removed) {
		layout = layout ? removePaneFromLayout(layout, pane.id) : null;
	}
	const panes = Object.fromEntries(
		Object.entries(tab.panes).filter(([, pane]) => !isIncognito(pane)),
	);
	const remaining = Object.keys(panes);
	if (!layout || remaining.length === 0) return null;
	const activePaneId =
		tab.activePaneId && panes[tab.activePaneId]
			? tab.activePaneId
			: (remaining[0] ?? null);
	return { ...tab, layout, panes, activePaneId };
}

/**
 * The layout as it is saved to disk: an incognito pane stays in memory only,
 * so it is left out, and a tab it leaves empty goes with it.
 */
export function withoutIncognitoPanes(
	state: WorkspaceState<PaneViewerData>,
): WorkspaceState<PaneViewerData> {
	let changed = false;
	const tabs: Tab<PaneViewerData>[] = [];
	for (const tab of state.tabs) {
		const kept = withoutIncognitoInTab(tab);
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
