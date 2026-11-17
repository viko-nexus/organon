/**
 * Organon sends no analytics and reads no remote feature flags. This client
 * keeps the call sites working and does nothing; every flag is off.
 */
type Properties = object;

export const posthog = {
	capture(_event: string, _properties?: Properties): void {},
	identify(_distinctId: string, _properties?: Properties): void {},
	register(_properties: Properties): void {},
	reset(): void {},
	setPersonProperties(_set?: Properties, _setOnce?: Properties): void {},
	setPersonPropertiesForFlags(
		_properties: Properties,
		_reload?: boolean,
	): void {},
	reloadFeatureFlags(): void {},
	isFeatureEnabled(_flag: string, _options?: object): boolean {
		return false;
	},
	opt_in_capturing(): void {},
	opt_out_capturing(): void {},
	people: {
		set(_properties: Properties): void {},
		set_once(_properties: Properties): void {},
	},
};

export function initPostHog(): void {}
