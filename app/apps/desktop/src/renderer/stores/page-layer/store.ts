import { create } from "zustand";
import { devtools, persist } from "zustand/middleware";
import type { LayerMode } from "./layerMode";
import type { LayerPage } from "./layerPage";

interface PageLayerState {
	/** How each page opens, set in Settings → Appearance; unset is a layer. */
	openModes: Partial<Record<LayerPage, LayerMode>>;
	/** The width each page's layer was last dragged to; unset is the default. */
	widths: Partial<Record<LayerPage, number>>;
	/** The workspace kept mounted under a layer; saved, so a layer open at restart reopens over it. */
	backgroundWorkspaceId: string | null;
	setOpenMode: (page: LayerPage, mode: LayerMode) => void;
	setWidth: (page: LayerPage, width: number) => void;
	resetWidth: (page: LayerPage) => void;
	setBackgroundWorkspaceId: (workspaceId: string) => void;
}

export const usePageLayerStore = create<PageLayerState>()(
	devtools(
		persist(
			(set) => ({
				openModes: {},
				widths: {},
				backgroundWorkspaceId: null,
				setOpenMode: (page, mode) =>
					set((state) => ({ openModes: { ...state.openModes, [page]: mode } })),
				setWidth: (page, width) =>
					set((state) => ({
						widths: { ...state.widths, [page]: Math.round(width) },
					})),
				resetWidth: (page) =>
					set((state) => {
						const { [page]: _reset, ...widths } = state.widths;
						return { widths };
					}),
				setBackgroundWorkspaceId: (backgroundWorkspaceId) =>
					set({ backgroundWorkspaceId }),
			}),
			{
				name: "page-layer",
				partialize: (state) => ({
					openModes: state.openModes,
					widths: state.widths,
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
