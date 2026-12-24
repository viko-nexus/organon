import { create } from "zustand";

interface SidebarSelectedFolderState {
	/**
	 * The sidebar project folder picked as the target for new projects; null
	 * puts them at the top level.
	 */
	folderKey: string | null;
	/** Selects the folder, or clears the selection when it is already selected. */
	toggle: (folderKey: string) => void;
	clear: () => void;
}

export const useSidebarSelectedFolderStore = create<SidebarSelectedFolderState>(
	(set) => ({
		folderKey: null,
		toggle: (folderKey) =>
			set((state) => ({
				folderKey: state.folderKey === folderKey ? null : folderKey,
			})),
		clear: () => set({ folderKey: null }),
	}),
);
