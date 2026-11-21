export interface ServersSettings {
	/** Off until the owner turns it on; nothing reads any server before. */
	enabled: boolean;
	showInSidebar: boolean;
	/** `~/.ssh/config` aliases left out of the Servers page. */
	hidden: string[];
	/** Read the shown servers in the background and notify on problems. */
	alerts: boolean;
}

export const DEFAULT_SERVERS_SETTINGS: ServersSettings = Object.freeze({
	enabled: false,
	showInSidebar: true,
	hidden: [],
	alerts: true,
});

export function normalizeServersSettings(raw: unknown): ServersSettings {
	const value = (raw ?? {}) as Partial<Record<keyof ServersSettings, unknown>>;
	return {
		enabled: value.enabled === true,
		showInSidebar:
			typeof value.showInSidebar === "boolean"
				? value.showInSidebar
				: DEFAULT_SERVERS_SETTINGS.showInSidebar,
		hidden: Array.isArray(value.hidden)
			? [
					...new Set(
						value.hidden.filter(
							(item): item is string => typeof item === "string",
						),
					),
				]
			: [],
		alerts:
			typeof value.alerts === "boolean"
				? value.alerts
				: DEFAULT_SERVERS_SETTINGS.alerts,
	};
}
