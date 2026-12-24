import { create } from "zustand";
import { devtools, persist } from "zustand/middleware";
import type { LayerPage } from "./layerPage";

interface PageLayerState {
	/** Off until the per-page setting lands (phase 22 step 4). */
	enabled: boolean;
	/** The width each page's layer was last dragged to; unset is the default. */
	widths: Partial<Record<LayerPage, number>>;
	/** The workspace kept mounted under a layer; in memory only. */
	backgroundWorkspaceId: string | null;
	setEnabled: (enabled: boolean) => void;
	setWidth: (page: LayerPage, width: number) => void;
	resetWidth: (page: LayerPage) => void;
	setBackgroundWorkspaceId: (workspaceId: string) => void;
}

export const usePageLayerStore = create<PageLayerState>()(
	devtools(
		persist(
			(set) => ({
				enabled: false,
				widths: {},
				backgroundWorkspaceId: null,
				setEnabled: (enabled) => set({ enabled }),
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
					enabled: state.enabled,
					widths: state.widths,
				}),
			},
		),
		{ name: "PageLayerStore" },
	),
);

export const usePageLayerEnabled = () =>
	usePageLayerStore((state) => state.enabled);
