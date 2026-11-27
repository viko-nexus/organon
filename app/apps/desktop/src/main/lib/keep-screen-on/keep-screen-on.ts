export interface DisplaySleepBlocker {
	start(type: "prevent-display-sleep"): number;
	stop(id: number): void;
}

export interface KeepScreenOnState {
	enabled: boolean;
	/** True while the display is held on. */
	active: boolean;
}

/**
 * Holds the display awake, and the computer with it, while the setting is on,
 * on battery too: what `caffeinate -d` does on a Mac. `powerSaveBlocker` does
 * the same on Windows and Linux.
 */
export function createKeepScreenOn({
	blocker,
	enabled,
}: {
	blocker: DisplaySleepBlocker;
	enabled: () => boolean;
}) {
	let blockId: number | null = null;

	const refresh = (): void => {
		if (enabled() && blockId === null) {
			blockId = blocker.start("prevent-display-sleep");
		} else if (!enabled() && blockId !== null) {
			blocker.stop(blockId);
			blockId = null;
		}
	};

	refresh();

	return {
		refresh,
		state(): KeepScreenOnState {
			return { enabled: enabled(), active: blockId !== null };
		},
		dispose(): void {
			if (blockId !== null) blocker.stop(blockId);
			blockId = null;
		},
	};
}

export type KeepScreenOn = ReturnType<typeof createKeepScreenOn>;
