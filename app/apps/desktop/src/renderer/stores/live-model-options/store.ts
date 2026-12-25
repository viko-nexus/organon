import { create } from "zustand";
import { devtools, persist } from "zustand/middleware";

interface LiveModelOptionsState {
	/**
	 * The new-workspace picker shows the models and efforts an agent last reported live,
	 * instead of the static catalog (phase 23 step 1b). On since switch B (1d-4c), together with
	 * the front door's `ORGANON_NEXT_LIVE_LAUNCH_OPTIONS`; a value saved off stays off.
	 */
	enabled: boolean;
	setEnabled: (enabled: boolean) => void;
}

export const useLiveModelOptionsStore = create<LiveModelOptionsState>()(
	devtools(
		persist(
			(set) => ({
				enabled: true,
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
