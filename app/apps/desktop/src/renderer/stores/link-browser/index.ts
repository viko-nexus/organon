import { create } from "zustand";
import { closeLinkTab, type LinkTabs, openLinkTab } from "./link-tabs";

export type { LinkTab, LinkTabs } from "./link-tabs";
export { MAX_LINK_TABS } from "./link-tabs";

export const LINK_PANEL_WIDTH = { min: 320, max: 1400, default: 560 };

export type LinkSource = "mail" | "messages";

const NO_TABS: LinkTabs = { tabs: [], active: null };

/** Links from Mail and Messages, as a side panel or header tabs; in memory only. */
export const useLinkBrowserStore = create<{
	/** The side panel's page. */
	url: string | null;
	/** Grows on each open, so the same link clicked again loads again. */
	requestId: number;
	width: number;
	tabs: Record<LinkSource, LinkTabs>;
	open: (url: string) => void;
	close: () => void;
	setWidth: (width: number) => void;
	openTab: (source: LinkSource, url: string) => void;
	closeTab: (source: LinkSource, id: string) => void;
	showTab: (source: LinkSource, id: string | null) => void;
	/** The page a tab shows now, so a tab that slept reopens on it. */
	setTabTitle: (
		source: LinkSource,
		id: string,
		title: string,
		url: string,
	) => void;
}>((set) => ({
	url: null,
	requestId: 0,
	width: LINK_PANEL_WIDTH.default,
	tabs: { mail: NO_TABS, messages: NO_TABS },
	open: (url) => set((state) => ({ url, requestId: state.requestId + 1 })),
	close: () => set({ url: null }),
	setWidth: (width) => set({ width }),
	openTab: (source, url) =>
		set((state) => ({
			tabs: {
				...state.tabs,
				[source]: openLinkTab(state.tabs[source], {
					id: crypto.randomUUID(),
					url,
					title: "",
				}),
			},
		})),
	closeTab: (source, id) =>
		set((state) => ({
			tabs: { ...state.tabs, [source]: closeLinkTab(state.tabs[source], id) },
		})),
	showTab: (source, id) =>
		set((state) => ({
			tabs: { ...state.tabs, [source]: { ...state.tabs[source], active: id } },
		})),
	setTabTitle: (source, id, title, url) =>
		set((state) => {
			const current = state.tabs[source];
			const tab = current.tabs.find((entry) => entry.id === id);
			if (tab?.title === title && tab.url === url) return state;
			return {
				tabs: {
					...state.tabs,
					[source]: {
						...current,
						tabs: current.tabs.map((tab) =>
							tab.id === id ? { ...tab, title, url } : tab,
						),
					},
				},
			};
		}),
}));
