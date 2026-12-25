import type { SessionConfigOption } from "@organon/chat/protocol";
import type { AgentChoice } from "@organon/chat-ui/ModelPicker";
import type { HostAgentConfig } from "@organon/host-service/settings";
import {
	getAgentEfforts,
	getAgentModelSupport,
} from "@organon/shared/agent-models";
import { PROVIDER_KEY_ENV } from "@organon/shared/provider-key";
import type { AgentProfile } from "renderer/routes/_authenticated/hooks/useAgentProfiles";
import {
	LAUNCH_EFFORT_OPTION_ID,
	LAUNCH_MODEL_OPTION_ID,
	type LaunchConfigLabels,
	launchConfigOptions,
	launchOptionValue,
} from "renderer/routes/_authenticated/utils/launchConfigOptions";

type Config = Pick<HostAgentConfig, "id" | "presetId" | "label" | "env">;
type BrainPatch = Partial<
	Pick<
		AgentProfile,
		"provider" | "model" | "reasoningEffort" | "providerAccountId"
	>
>;

/** The provider tab for no provider: the agent's default. */
export const BRAIN_DEFAULT_PROVIDER = "__default__";

export type BrainPickerLabels = LaunchConfigLabels & {
	defaultProvider: string;
	unavailable: (id: string) => string;
};

/**
 * A stored value the list lacks stays shown and picked, as the Brain dropdowns show it: also
 * with no list, such as a model on a custom provider.
 */
function keepStored(
	options: SessionConfigOption[],
	base: Pick<SessionConfigOption, "id" | "label" | "category">,
	stored: string | null,
	labels: BrainPickerLabels,
) {
	if (!stored) return;
	let option = options.find((o) => o.id === base.id);
	if (!option) {
		option = { ...base, currentValue: stored, options: [] };
		options.push(option);
	}
	if (option.options.some((o) => o.id === stored)) return;
	option.options.push({ id: stored, label: labels.unavailable(stored) });
	option.currentValue = stored;
}

/**
 * The Brain group on the shared `ModelPicker` (phase 23 step 7a): one tab per provider that
 * opens as a chat, the catalog's models and efforts with the new-workspace picker's names. A
 * custom provider picks its own model, so it offers none.
 */
export function brainPicker(input: {
	configs: readonly Config[];
	opensAsChat: (presetId: string) => boolean;
	provider: string | null;
	model: string | null;
	effort: string | null;
	labels: BrainPickerLabels;
}): {
	agents: AgentChoice[];
	currentKey: string;
	configOptions: SessionConfigOption[];
} {
	const { labels } = input;
	const providers = input.configs.filter((c) => input.opensAsChat(c.presetId));
	const support = (config: Config) =>
		config.env[PROVIDER_KEY_ENV]
			? undefined
			: getAgentModelSupport(config.presetId);
	const agents: AgentChoice[] = [
		{
			key: BRAIN_DEFAULT_PROVIDER,
			presetId: BRAIN_DEFAULT_PROVIDER,
			label: labels.defaultProvider,
			models: [],
		},
		...providers.map((config) => ({
			key: config.id,
			presetId: config.presetId,
			configId: config.id,
			label: config.label,
			models: (support(config)?.models ?? []).map(({ id, label }) => ({
				id,
				label,
			})),
		})),
	];
	if (
		input.provider &&
		!providers.some((config) => config.id === input.provider)
	) {
		agents.push({
			key: input.provider,
			presetId: input.provider,
			label: labels.unavailable(input.provider),
			models: [],
		});
	}
	const current = providers.find((config) => config.id === input.provider);
	const modelSupport = current && support(current);
	const configOptions = launchConfigOptions({
		modelSupport,
		selectedModel: input.model,
		efforts: modelSupport
			? getAgentEfforts(modelSupport.presetId, input.model ?? undefined)
			: [],
		selectedEffort: input.effort,
		labels,
	});
	const model = { id: LAUNCH_MODEL_OPTION_ID, label: labels.model } as const;
	const effort = { id: LAUNCH_EFFORT_OPTION_ID, label: labels.effort } as const;
	keepStored(
		configOptions,
		{ ...model, category: "model" },
		input.model,
		labels,
	);
	keepStored(
		configOptions,
		{ ...effort, category: "thought_level" },
		input.effort,
		labels,
	);
	return {
		agents,
		currentKey: input.provider ?? BRAIN_DEFAULT_PROVIDER,
		configOptions,
	};
}

/** What picking another provider saves: as the Provider dropdown, the rest starts over. */
export function brainProviderPatch(
	key: string | undefined,
	model: { id: string } | null,
): BrainPatch {
	return {
		provider: !key || key === BRAIN_DEFAULT_PROVIDER ? null : key,
		model: model?.id ?? null,
		reasoningEffort: null,
		providerAccountId: null,
	};
}

/** What a model or effort pick saves: a new model starts its effort over, as the dropdowns do. */
export function brainOptionPatch(
	configId: string,
	value: string,
): BrainPatch | null {
	const picked = launchOptionValue(value);
	if (configId === LAUNCH_MODEL_OPTION_ID)
		return { model: picked, reasoningEffort: null };
	if (configId === LAUNCH_EFFORT_OPTION_ID) return { reasoningEffort: picked };
	return null;
}
