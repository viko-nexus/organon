import type { SessionConfigOption } from "@organon/chat/protocol";
import { isCustomProvider } from "renderer/routes/_authenticated/settings/providers/components/ProviderList/utils/customProviders";
import type { ChatProviderRow } from "renderer/routes/_authenticated/utils/chatProviderRows";
import { LAUNCH_MODEL_OPTION_ID } from "renderer/routes/_authenticated/utils/launchConfigOptions";
import {
	isCustomProviderKey,
	isNineRouterConfig,
	type ProviderEntry,
} from "renderer/routes/_authenticated/utils/providerEntries";

/**
 * How a workspace launch starts on a picked provider row: the agent config it runs under, the
 * provider list entry (its login and 9Router upstream), and, for a 9Router upstream or a custom
 * provider, the only models it offers. `configId` is null when no config runs the row.
 */
export function providerRowLaunch(
	row: ChatProviderRow,
	entries: readonly ProviderEntry[],
	configs: ReadonlyArray<{
		id: string;
		presetId: string;
		label: string;
		env?: Record<string, string>;
	}>,
) {
	const entry = entries.find((candidate) => candidate.key === row.key);
	const configId =
		row.configId ??
		configs.find(
			(config) =>
				config.presetId === row.presetId &&
				!isNineRouterConfig(config) &&
				!isCustomProvider(config),
		)?.id ??
		null;
	const fixedModels =
		entry?.launch?.model || isCustomProviderKey(row.key) ? row.models : null;
	return { configId, entry, fixedModels };
}

/** The picker's model control for a row that serves only its own models. */
export function fixedModelOptions(
	models: ReadonlyArray<{ id: string; label: string }>,
	label: string,
): SessionConfigOption[] {
	const first = models[0];
	return first
		? [
				{
					id: LAUNCH_MODEL_OPTION_ID,
					label,
					category: "model",
					currentValue: first.id,
					options: models.map(({ id, label }) => ({ id, label })),
				},
			]
		: [];
}
