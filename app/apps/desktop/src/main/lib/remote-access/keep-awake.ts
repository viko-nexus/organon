export interface PowerSource {
	isOnBatteryPower(): boolean;
	on(event: "on-ac" | "on-battery", listener: () => void): void;
	off(event: "on-ac" | "on-battery", listener: () => void): void;
}

export interface SleepBlocker {
	start(type: "prevent-app-suspension"): number;
	stop(id: number): void;
}

export interface KeepAwakeState {
	enabled: boolean;
	/** True while the Mac is held awake: enabled and plugged in. */
	active: boolean;
	onBattery: boolean;
}

/**
 * Keeps the Mac from sleeping while it is plugged in and the setting is on,
 * so it stays reachable over Screen Sharing. On battery it lets the Mac sleep.
 */
export function createKeepAwake({
	power,
	blocker,
	enabled,
}: {
	power: PowerSource;
	blocker: SleepBlocker;
	enabled: () => boolean;
}) {
	let blockId: number | null = null;

	const refresh = (): void => {
		const shouldBlock = enabled() && !power.isOnBatteryPower();
		if (shouldBlock && blockId === null) {
			blockId = blocker.start("prevent-app-suspension");
		} else if (!shouldBlock && blockId !== null) {
			blocker.stop(blockId);
			blockId = null;
		}
	};

	power.on("on-ac", refresh);
	power.on("on-battery", refresh);
	refresh();

	return {
		refresh,
		state(): KeepAwakeState {
			return {
				enabled: enabled(),
				active: blockId !== null,
				onBattery: power.isOnBatteryPower(),
			};
		},
		dispose(): void {
			power.off("on-ac", refresh);
			power.off("on-battery", refresh);
			if (blockId !== null) blocker.stop(blockId);
			blockId = null;
		},
	};
}

export type KeepAwake = ReturnType<typeof createKeepAwake>;
