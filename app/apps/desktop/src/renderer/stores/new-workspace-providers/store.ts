import { create } from "zustand";
import { devtools, persist } from "zustand/middleware";

interface NewWorkspaceProvidersState {
	/**
	 * The New Workspace picker shows the chat panel's provider rows, and no agent that opens only
	 * in a terminal (phase 25, D-126). On since its switch (step 25-4); a value saved off stays off.
	 */
	enabled: boolean;
	setEnabled: (enabled: boolean) => void;
}

export const useNewWorkspaceProvidersStore =
	create<NewWorkspaceProvidersState>()(
		devtools(
			persist(
				(set) => ({
					enabled: true,
					setEnabled: (enabled) => set({ enabled }),
				}),
				{
					name: "new-workspace-providers",
					partialize: (state) => ({ enabled: state.enabled }),
				},
			),
			{ name: "NewWorkspaceProvidersStore" },
		),
	);

export const useNewWorkspaceProvidersEnabled = () =>
	useNewWorkspaceProvidersStore((state) => state.enabled);
