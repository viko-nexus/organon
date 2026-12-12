import type { HostAgentConfig } from "@organon/host-service/settings";
import { isCustomProvider } from "../../../ProviderList/utils/customProviders";

/** One choice per CLI that opens as a chat, named after its first provider agent. */
export function chatProviderChoices(
	configs: ReadonlyArray<
		Pick<HostAgentConfig, "presetId" | "label" | "parentId" | "env">
	>,
	opensAsChat: (presetId: string) => boolean,
): Array<{ presetId: string; label: string }> {
	const seen = new Set<string>();
	return configs.flatMap((config) => {
		if (
			config.parentId ||
			isCustomProvider(config) ||
			seen.has(config.presetId) ||
			!opensAsChat(config.presetId)
		)
			return [];
		seen.add(config.presetId);
		return [{ presetId: config.presetId, label: config.label }];
	});
}
