import type { SessionConfigOption } from "@organon/chat/protocol";
import {
	type AgentEffortOption,
	type AgentModelSupport,
	getAgentEfforts,
	isCuratedAgentModel,
} from "@organon/shared/agent-models";

export const AGENT_DEFAULT_OPTION_ID = "__agent_default__";
export const LAUNCH_MODEL_OPTION_ID = "model";
export const LAUNCH_EFFORT_OPTION_ID = "effort";

export type LaunchConfigLabels = {
	model: string;
	defaultModel: string;
	effort: string;
	defaultEffort: string;
};

type Entry = { id: string; label: string };

function withDefault(
	defaultLabel: string,
	entries: readonly Entry[],
	selected: string | null,
): Pick<SessionConfigOption, "currentValue" | "options"> {
	const options = [
		{ id: AGENT_DEFAULT_OPTION_ID, label: defaultLabel },
		...entries.map(({ id, label }) => ({ id, label })),
	];
	return {
		currentValue: entries.some((entry) => entry.id === selected)
			? (selected as string)
			: AGENT_DEFAULT_OPTION_ID,
		options,
	};
}

export function launchConfigOptions(input: {
	modelSupport: AgentModelSupport | undefined;
	selectedModel: string | null;
	efforts: readonly AgentEffortOption[];
	selectedEffort: string | null;
	labels: LaunchConfigLabels;
}): SessionConfigOption[] {
	const { labels } = input;
	const options: SessionConfigOption[] = [];
	if (input.modelSupport) {
		options.push({
			id: LAUNCH_MODEL_OPTION_ID,
			label: labels.model,
			category: "model",
			...withDefault(
				labels.defaultModel,
				input.modelSupport.models,
				input.selectedModel,
			),
		});
	}
	if (input.efforts.length > 0) {
		options.push({
			id: LAUNCH_EFFORT_OPTION_ID,
			label: labels.effort,
			category: "thought_level",
			...withDefault(labels.defaultEffort, input.efforts, input.selectedEffort),
		});
	}
	return options;
}

/** The id ACP agents give their own default model (Claude's "Default (recommended)"). */
const LIVE_DEFAULT_MODEL_ID = "default";

/**
 * The picker from the options an agent last reported live (phase 23 step 1b), in the shape
 * `launchConfigOptions` gives, with the live names. Only choices a launch accepts stay: catalog
 * ids, plus the agent's own default, which launches as no pick. So no launch, terminal or chat,
 * gets a live-only value. Efforts belong to the model they were reported for, so they show only
 * while that model is picked. `null` when no live model choice is left: keep to the catalog.
 */
export function liveLaunchConfigOptions(input: {
	live: readonly SessionConfigOption[];
	presetId: string;
	selectedModel: string | null;
	selectedEffort: string | null;
	labels: Pick<LaunchConfigLabels, "defaultModel" | "defaultEffort">;
}): SessionConfigOption[] | null {
	const { live, presetId, labels } = input;
	const model = live.find((option) => option.category === "model");
	const models = (model?.options ?? []).filter((choice) =>
		isCuratedAgentModel(presetId, choice.id),
	);
	if (!model || models.length === 0) return null;
	const agentDefault = model.options.find(
		(choice) => choice.id === LIVE_DEFAULT_MODEL_ID,
	);
	const options: SessionConfigOption[] = [
		{
			id: LAUNCH_MODEL_OPTION_ID,
			label: model.label,
			category: "model",
			...withDefault(
				agentDefault?.label ?? labels.defaultModel,
				models,
				input.selectedModel,
			),
		},
	];
	const picked = models.some((choice) => choice.id === input.selectedModel)
		? (input.selectedModel as string)
		: LIVE_DEFAULT_MODEL_ID;
	const effort = live.find((option) => option.category === "thought_level");
	const catalog = getAgentEfforts(presetId, input.selectedModel ?? undefined);
	const efforts = (effort?.options ?? []).filter((choice) =>
		catalog.some((known) => known.id === choice.id),
	);
	if (effort && efforts.length > 0 && picked === model.currentValue) {
		options.push({
			id: LAUNCH_EFFORT_OPTION_ID,
			label: effort.label,
			category: "thought_level",
			...withDefault(labels.defaultEffort, efforts, input.selectedEffort),
		});
	}
	return options;
}

/** What a launch sends for the picker option `id`: the value it shows, or no pick for its default. */
export function launchPick(
	options: readonly SessionConfigOption[],
	id: string,
): string | null {
	const shown = options.find((option) => option.id === id)?.currentValue;
	return shown ? launchOptionValue(shown) : null;
}

export function launchOptionValue(value: string): string | null {
	return value === AGENT_DEFAULT_OPTION_ID ? null : value;
}
