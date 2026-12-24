import { create } from "zustand";
import { devtools, persist } from "zustand/middleware";
import type { LayerMode } from "./layerMode";
import type { LayerPage } from "./layerPage";

interface PageLayerState {
	/** How each page opens, set in Settings → Appearance; unset is a layer. */
	openModes: Partial<Record<LayerPage, LayerMode>>;
	/** The width the layer was last dragged to, on any page; null is the default. */
	width: number | null;
	/** The workspace kept mounted under a layer; saved, so a layer open at restart reopens over it. */
	backgroundWorkspaceId: string | null;
	setOpenMode: (page: LayerPage, mode: LayerMode) => void;
	setWidth: (width: number) => void;
	resetWidth: () => void;
	setBackgroundWorkspaceId: (workspaceId: string) => void;
}

export const usePageLayerStore = create<PageLayerState>()(
	devtools(
		persist(
			(set) => ({
				openModes: {},
				width: null,
				backgroundWorkspaceId: null,
				setOpenMode: (page, mode) =>
					set((state) => ({ openModes: { ...state.openModes, [page]: mode } })),
				setWidth: (width) => set({ width: Math.round(width) }),
				resetWidth: () => set({ width: null }),
				setBackgroundWorkspaceId: (backgroundWorkspaceId) =>
					set({ backgroundWorkspaceId }),
			}),
			{
				name: "page-layer",
				// v1: one width for all pages, not one per page. The old widths
				// carry no time, so the default (the max) replaces them.
				version: 1,
				migrate: (persisted) => {
					const { widths: _widths, ...state } = persisted as Record<
						string,
						unknown
					>;
					return { ...state, width: null } as unknown as PageLayerState;
				},
				partialize: (state) => ({
					openModes: state.openModes,
					width: state.width,
					backgroundWorkspaceId: state.backgroundWorkspaceId,
				}),
			},
		),
		{ name: "PageLayerStore" },
	),
);

/** How `page` opens from the sidebar (D-115: a layer unless set otherwise). */
export const usePageOpenMode = (page: LayerPage | null): LayerMode =>
	usePageLayerStore((state) =>
		page ? (state.openModes[page] ?? "layer") : "layer",
	);
