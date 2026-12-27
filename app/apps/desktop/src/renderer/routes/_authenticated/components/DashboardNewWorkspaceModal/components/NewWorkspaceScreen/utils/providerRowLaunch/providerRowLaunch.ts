import type { SessionConfigOption } from "@organon/chat/protocol";
import { selectNewChatEntry } from "renderer/routes/_authenticated/_dashboard/v2-workspace/$workspaceId/hooks/useNewChatEntry";
import { isCustomProvider } from "renderer/routes/_authenticated/settings/providers/components/ProviderList/utils/customProviders";
import type { ChatProviderRow } from "renderer/routes/_authenticated/utils/chatProviderRows";
import {
	LAUNCH_EFFORT_OPTION_ID,
	LAUNCH_FAST_OPTION_ID,
	LAUNCH_MODEL_OPTION_ID,
	launchOptionValue,
} from "renderer/routes/_authenticated/utils/launchConfigOptions";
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

/** Why a launch from the provider rows cannot start yet: their inputs are loading, or no row exists. */
export function providerRowsBlocker(input: {
	ready: boolean;
	rowCount: number;
}): "loading" | "empty" | null {
	if (!input.ready) return "loading";
	return input.rowCount === 0 ? "empty" : null;
}

/** The model a switch to `row` saves for its agent; a row's own model is not saved. */
export function switchModelPick(
	row: ChatProviderRow,
	entries: readonly ProviderEntry[],
	configs: Parameters<typeof providerRowLaunch>[2],
	model: { id: string } | null,
): { agent: string; model: string } | null {
	if (!model || providerRowLaunch(row, entries, configs).fixedModels)
		return null;
	return { agent: row.key, model: model.id };
}

/** What a picker change saves; nothing on a row that serves only its own models. */
export function launchOptionPick(
	configId: string,
	value: string,
	fixedRow: boolean,
):
	| { kind: "model" | "effort"; value: string | null }
	| { kind: "fast"; value: string }
	| null {
	if (fixedRow) return null;
	if (configId === LAUNCH_MODEL_OPTION_ID)
		return { kind: "model", value: launchOptionValue(value) };
	if (configId === LAUNCH_EFFORT_OPTION_ID)
		return { kind: "effort", value: launchOptionValue(value) };
	if (configId === LAUNCH_FAST_OPTION_ID) return { kind: "fast", value };
	return null;
}

/**
 * Makes the entry's login the default, then creates. One submit at a time: a second Enter while
 * the login is set does nothing. A failed login change creates nothing.
 */
export async function submitOnEntry(input: {
	latch: { current: boolean };
	entry: ProviderEntry | undefined;
	accounts: Parameters<typeof selectNewChatEntry>[1];
	setDefaultAccount: Parameters<typeof selectNewChatEntry>[2];
	create: () => Promise<unknown>;
	onError: (error: unknown) => void;
}): Promise<boolean> {
	if (input.latch.current) return false;
	input.latch.current = true;
	try {
		if (input.entry) {
			try {
				await selectNewChatEntry(
					input.entry,
					input.accounts,
					input.setDefaultAccount,
				);
			} catch (error) {
				input.onError(error);
				return false;
			}
		}
		await input.create();
		return true;
	} finally {
		input.latch.current = false;
	}
}
