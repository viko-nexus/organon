import type { WorkspaceStore } from "@organon/panes";
import type { StoreApi } from "zustand/vanilla";
import type { PaneViewerData } from "../../types";

/**
 * Opens a URL in the right pane area. By default it reuses the unpinned
 * browser in the active tab; `newTab` (chat links) never replaces a page: it
 * shows the tab that already has this URL, or opens a new one.
 */
export function openUrlInRightPane(
	store: StoreApi<WorkspaceStore<PaneViewerData>>,
	url: string,
	options: { newTab?: boolean } = {},
): void {
	const state = store.getState();
	const newPane = { kind: "browser", data: { url } };
	if (options.newTab) {
		const open = state.tabs.find((tab) =>
			Object.values(tab.panes).some(
				(pane) =>
					pane.kind === "browser" &&
					(pane.data as { url?: string }).url === url,
			),
		);
		if (open) state.setActiveTab(open.id);
		else state.addTab({ panes: [newPane] });
		return;
	}
	const activeTab = state.getActiveTab();
	const browser =
		activeTab &&
		Object.values(activeTab.panes).find(
			(pane) => pane.kind === "browser" && !pane.pinned,
		);
	if (activeTab && browser) {
		state.replacePane({ tabId: activeTab.id, paneId: browser.id, newPane });
		return;
	}
	state.addTab({ panes: [newPane] });
}
