export interface KeepScreenOnSettings {
	/** Hold the display, and with it the computer, awake while Organon runs. */
	enabled: boolean;
}

export const DEFAULT_KEEP_SCREEN_ON_SETTINGS: KeepScreenOnSettings = {
	enabled: false,
};

export function normalizeKeepScreenOnSettings(
	raw: unknown,
): KeepScreenOnSettings {
	const enabled = (raw as Partial<KeepScreenOnSettings> | null)?.enabled;
	return { enabled: enabled === true };
}
