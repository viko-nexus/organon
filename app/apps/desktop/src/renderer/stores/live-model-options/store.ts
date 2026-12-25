import { create } from "zustand";
import { devtools, persist } from "zustand/middleware";

interface LiveModelOptionsState {
	/**
	 * The new-workspace picker shows the models and efforts an agent last reported live,
	 * instead of the static catalog (phase 23 step 1b). Off until its switch PR.
	 */
	enabled: boolean;
	setEnabled: (enabled: boolean) => void;
}

export const useLiveModelOptionsStore = create<LiveModelOptionsState>()(
	devtools(
		persist(
			(set) => ({
				enabled: false,
				setEnabled: (enabled) => set({ enabled }),
			}),
			{
				name: "live-model-options",
				partialize: (state) => ({ enabled: state.enabled }),
			},
		),
		{ name: "LiveModelOptionsStore" },
	),
);

export const useLiveModelOptionsEnabled = () =>
	useLiveModelOptionsStore((state) => state.enabled);
