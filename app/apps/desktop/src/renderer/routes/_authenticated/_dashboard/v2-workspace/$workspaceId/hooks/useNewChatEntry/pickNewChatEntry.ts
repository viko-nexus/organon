import { acpHarnessForPreset } from "@organon/chat/core";
import {
	isCustomProviderKey,
	type ProviderEntry,
} from "renderer/routes/_authenticated/utils/providerEntries";

/**
 * The first entry that runs as a chat and has quota, never a custom provider. The Providers page's default provider goes
 * first; with no quota left there, the list order decides.
 */
export function pickNewChatEntry(
	entries: readonly ProviderEntry[],
	preferPresetId?: string,
): ProviderEntry | undefined {
	const usable = entries.filter(
		(candidate) =>
			candidate.launch &&
			!candidate.exhausted &&
			!isCustomProviderKey(candidate.key) &&
			acpHarnessForPreset(candidate.launch.presetId),
	);
	return (
		usable.find((candidate) => candidate.launch?.presetId === preferPresetId) ??
		usable[0]
	);
}
