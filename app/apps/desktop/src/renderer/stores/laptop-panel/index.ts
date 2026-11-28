import { create } from "zustand";

export const LAPTOP_PANEL_WIDTH = { min: 320, max: 1400, default: 560 };

export type LaptopTabKind = "new" | "browser" | "files" | "terminal";

export interface LaptopTab {
	id: string;
	kind: LaptopTabKind;
	/** The browser's first page, and the title of the page it shows. */
	url?: string;
	title?: string;
	/** The folder a files tab shows, and the file open in it. */
	folder?: string;
	file?: string;
}

interface LaptopPanelState {
	isOpen: boolean;
	width: number;
	tabs: LaptopTab[];
	activeId: string | null;
	toggle: () => void;
	setWidth: (width: number) => void;
	openTab: (kind: LaptopTabKind) => void;
	/** Turns new tab `id` into a tab of `kind`. */
	choose: (
		id: string,
		kind: Exclude<LaptopTabKind, "new">,
		data?: Pick<LaptopTab, "url" | "folder">,
	) => void;
	update: (id: string, patch: Partial<Omit<LaptopTab, "id">>) => void;
	activate: (id: string) => void;
	close: (id: string) => void;
}

const newTab = (kind: LaptopTabKind): LaptopTab => ({
	id: crypto.randomUUID(),
	kind,
});

/** The browser, files and terminal beside Mail and Messages; in memory only. */
export const useLaptopPanelStore = create<LaptopPanelState>((set) => ({
	isOpen: false,
	width: LAPTOP_PANEL_WIDTH.default,
	tabs: [],
	activeId: null,
	toggle: () =>
		set((state) => {
			if (state.isOpen) return { isOpen: false };
			if (state.tabs.length > 0) return { isOpen: true };
			const tab = newTab("new");
			return { isOpen: true, tabs: [tab], activeId: tab.id };
		}),
	setWidth: (width) => set({ width }),
	openTab: (kind) =>
		set((state) => {
			const tab = newTab(kind);
			return { isOpen: true, tabs: [...state.tabs, tab], activeId: tab.id };
		}),
	choose: (id, kind, data) =>
		set((state) => ({
			tabs: state.tabs.map((tab) =>
				tab.id === id ? { ...data, id, kind } : tab,
			),
		})),
	update: (id, patch) =>
		set((state) => ({
			tabs: state.tabs.map((tab) =>
				tab.id === id ? { ...tab, ...patch } : tab,
			),
		})),
	activate: (id) => set({ activeId: id }),
	close: (id) =>
		set((state) => {
			const index = state.tabs.findIndex((tab) => tab.id === id);
			const tabs = state.tabs.filter((tab) => tab.id !== id);
			const fallback = tabs[Math.min(index, tabs.length - 1)] ?? null;
			return {
				tabs,
				activeId:
					state.activeId === id ? (fallback?.id ?? null) : state.activeId,
				isOpen: tabs.length > 0 && state.isOpen,
			};
		}),
}));
