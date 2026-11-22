import { create } from "zustand";

export const LINK_PANEL_WIDTH = { min: 320, max: 1400, default: 560 };

/** The link panel of Mail and Messages; kept in memory only. */
export const useLinkBrowserStore = create<{
	url: string | null;
	/** Grows on each open, so the same link clicked again loads again. */
	requestId: number;
	width: number;
	open: (url: string) => void;
	close: () => void;
	setWidth: (width: number) => void;
}>((set) => ({
	url: null,
	requestId: 0,
	width: LINK_PANEL_WIDTH.default,
	open: (url) => set((state) => ({ url, requestId: state.requestId + 1 })),
	close: () => set({ url: null }),
	setWidth: (width) => set({ width }),
}));
