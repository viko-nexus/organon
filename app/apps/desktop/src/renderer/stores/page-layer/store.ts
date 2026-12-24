import { create } from "zustand";
import { devtools, persist } from "zustand/middleware";

interface PageLayerState {
	/** Off until the per-page setting lands (phase 22 step 4). */
	enabled: boolean;
	/** The workspace kept mounted under a layer; in memory only. */
	backgroundWorkspaceId: string | null;
	setEnabled: (enabled: boolean) => void;
	setBackgroundWorkspaceId: (workspaceId: string) => void;
}

export const usePageLayerStore = create<PageLayerState>()(
	devtools(
		persist(
			(set) => ({
				enabled: false,
				backgroundWorkspaceId: null,
				setEnabled: (enabled) => set({ enabled }),
				setBackgroundWorkspaceId: (backgroundWorkspaceId) =>
					set({ backgroundWorkspaceId }),
			}),
			{
				name: "page-layer",
				partialize: (state) => ({ enabled: state.enabled }),
			},
		),
		{ name: "PageLayerStore" },
	),
);

export const usePageLayerEnabled = () =>
	usePageLayerStore((state) => state.enabled);
