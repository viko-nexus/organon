import { powerSaveBlocker } from "electron";
import { appState } from "main/lib/app-state";
import { createKeepScreenOn, type KeepScreenOn } from "./keep-screen-on";

let keepScreenOn: KeepScreenOn | null = null;

/** Applies the setting from launch on; call once the app state is loaded. */
export function getKeepScreenOn(): KeepScreenOn {
	keepScreenOn ??= createKeepScreenOn({
		blocker: powerSaveBlocker,
		enabled: () => appState.data.keepScreenOnState.enabled,
	});
	return keepScreenOn;
}
