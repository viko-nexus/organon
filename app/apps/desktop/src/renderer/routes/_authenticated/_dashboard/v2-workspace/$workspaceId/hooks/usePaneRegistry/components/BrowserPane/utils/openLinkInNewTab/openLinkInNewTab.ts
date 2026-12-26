import type { WorkspaceStore } from "@organon/panes";
import type { StoreApi } from "zustand/vanilla";
import type { BrowserPaneData, PaneViewerData } from "../../../../../../types";

/**
 * The tab each tab last opened a link into, so links opened one after another
 * line up in the order they were opened, as in Chrome. One small entry per tab
 * that has opened a link, for the life of the window.
 */
const lastOpenedFrom = new Map<string, string>();

/**
 * Open a link from a browser pane in a new browser tab after the pane's own
 * tab, the way a browser opens a `target="_blank"` link. A background link
 * (Cmd+click, middle click) leaves the current tab in front.
 */
export function openLinkInNewTab({
	store,
	tabId,
	url,
	background,
	incognito = false,
	paneId,
}: {
	store: StoreApi<WorkspaceStore<PaneViewerData>>;
	tabId: string;
	url: string;
	background: boolean;
	incognito?: boolean;
	/** Main names the pane when browser tabs over CDP are on (phase 24). */
	paneId?: string;
}): void {
	const { tabs } = store.getState();
	const previous = lastOpenedFrom.get(tabId);
	const previousIndex = previous
		? tabs.findIndex((tab) => tab.id === previous)
		: -1;
	const openerIndex = tabs.findIndex((tab) => tab.id === tabId);
	const afterTabId = previous && previousIndex > openerIndex ? previous : tabId;
	const id = `tab-${crypto.randomUUID()}`;
	store.getState().addTab({
		id,
		panes: [
			{
				...(paneId ? { id: paneId } : {}),
				kind: "browser",
				data: (incognito ? { url, incognito } : { url }) as BrowserPaneData,
			},
		],
		afterTabId,
		activate: !background,
		reuse: false,
	});
	lastOpenedFrom.set(tabId, id);
}
