import type { WorkspaceStore } from "@organon/panes";
import type { StoreApi } from "zustand/vanilla";
import type { BrowserPaneData, PaneViewerData } from "../../../../../../types";

/**
 * Open a link from a browser pane in a new browser tab right after the pane's
 * own tab, the way a browser opens a `target="_blank"` link. A background link
 * (Cmd+click, middle click) leaves the current tab in front.
 */
export function openLinkInNewTab({
	store,
	tabId,
	url,
	background,
}: {
	store: StoreApi<WorkspaceStore<PaneViewerData>>;
	tabId: string;
	url: string;
	background: boolean;
}): void {
	store.getState().addTab({
		panes: [{ kind: "browser", data: { url } as BrowserPaneData }],
		afterTabId: tabId,
		activate: !background,
		reuse: false,
	});
}
