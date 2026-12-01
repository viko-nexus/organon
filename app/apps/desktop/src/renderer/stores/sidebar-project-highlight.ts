import { create } from "zustand";

const HIGHLIGHT_MS = 3000;

interface SidebarProjectHighlightState {
	/** The project the sidebar opens its folders to and flashes, if any. */
	projectId: string | null;
	highlight: (projectId: string) => void;
}

let clearTimer: ReturnType<typeof setTimeout> | undefined;

export const useSidebarProjectHighlightStore =
	create<SidebarProjectHighlightState>((set) => ({
		projectId: null,
		highlight: (projectId) => {
			clearTimeout(clearTimer);
			set({ projectId });
			clearTimer = setTimeout(() => set({ projectId: null }), HIGHLIGHT_MS);
		},
	}));
