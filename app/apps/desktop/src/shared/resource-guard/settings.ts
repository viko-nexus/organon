export interface ResourceGuardSettings {
	enabled: boolean;
}

export const DEFAULT_RESOURCE_GUARD_SETTINGS: ResourceGuardSettings = {
	enabled: true,
};

export function normalizeResourceGuardSettings(
	raw: unknown,
): ResourceGuardSettings {
	const enabled = (raw as Partial<ResourceGuardSettings> | null)?.enabled;
	return {
		enabled:
			typeof enabled === "boolean"
				? enabled
				: DEFAULT_RESOURCE_GUARD_SETTINGS.enabled,
	};
}
