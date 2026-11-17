/**
 * Feature flags used to come from PostHog. Organon has no flag service: every
 * flag is off, which matches how the app ran in the phase 1 baseline.
 */
export function useFeatureFlagEnabled(_flag: string): boolean {
	return false;
}

export function useFeatureFlagPayload(_flag: string): undefined {
	return undefined;
}
