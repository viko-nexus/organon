export interface LinkTab {
	id: string;
	url: string;
	title: string;
}

export interface LinkTabs {
	tabs: LinkTab[];
	/** The tab on screen; null shows the page itself. */
	active: string | null;
}

/** Each kept tab keeps a web page alive, so their number is bounded. */
export const MAX_LINK_TABS = 6;

export function openLinkTab(state: LinkTabs, tab: LinkTab): LinkTabs {
	return { tabs: [...state.tabs, tab].slice(-MAX_LINK_TABS), active: tab.id };
}

export function closeLinkTab(state: LinkTabs, id: string): LinkTabs {
	const index = state.tabs.findIndex((tab) => tab.id === id);
	const tabs = state.tabs.filter((tab) => tab.id !== id);
	if (state.active !== id) return { tabs, active: state.active };
	return { tabs, active: index > 0 ? (tabs[index - 1]?.id ?? null) : null };
}
