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
/** The id the chat-ui `ModelPicker` shows as its Fast toggle. */
export const LAUNCH_FAST_OPTION_ID = "fast";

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

/** The agent's own Fast toggle (Claude's `fast`, Codex's `fast-mode`), as an on/off pair. */
function liveFastOption(
	live: readonly SessionConfigOption[],
): SessionConfigOption | undefined {
	return live.find(
		(option) =>
			(option.id === "fast" || option.id === "fast-mode") &&
			["on", "off"].every((value) =>
				option.options.some((choice) => choice.id === value),
			),
	);
}

/**
 * The picker from the options an agent last reported live (phase 23 step 1b), in the shape
 * `launchConfigOptions` gives, with the live names. Only choices a launch accepts stay: catalog
 * ids, plus the agent's own default, which launches as no pick. So no terminal launch, and no
 * chat launch that may start on Node, gets a live-only value. A `rustChat` launch starts in
 * Rust's chat create, which takes what the agent reported (step 1d-4): it also offers the live-only
 * models and efforts and the Fast toggle. Efforts belong to the model they were reported for, so
 * they show only while that model is picked. `null` when no live model choice is left: keep to
 * the catalog.
 */
export function liveLaunchConfigOptions(input: {
	live: readonly SessionConfigOption[];
	presetId: string;
	selectedModel: string | null;
	selectedEffort: string | null;
	selectedFast?: string | null;
	rustChat?: boolean;
	labels: Pick<LaunchConfigLabels, "defaultModel" | "defaultEffort">;
}): SessionConfigOption[] | null {
	const { live, presetId, labels, rustChat = false } = input;
	const model = live.find((option) => option.category === "model");
	const models = (model?.options ?? []).filter((choice) =>
		rustChat
			? choice.id !== LIVE_DEFAULT_MODEL_ID
			: isCuratedAgentModel(presetId, choice.id),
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
	const userPicked = models.some((choice) => choice.id === input.selectedModel);
	// An agent with no default of its own (Antigravity, Codex) offers the efforts of the model it
	// reported.
	const reported =
		!agentDefault && models.some((choice) => choice.id === model.currentValue)
			? model.currentValue
			: undefined;
	const picked = userPicked
		? (input.selectedModel as string)
		: (reported ?? LIVE_DEFAULT_MODEL_ID);
	const effort = live.find((option) => option.category === "thought_level");
	const catalog = getAgentEfforts(
		presetId,
		picked === LIVE_DEFAULT_MODEL_ID ? undefined : picked,
	);
	const efforts = (effort?.options ?? []).filter(
		(choice) => rustChat || catalog.some((known) => known.id === choice.id),
	);
	if (effort && efforts.length > 0 && picked === model.currentValue) {
		const effortOption = withDefault(
			labels.defaultEffort,
			efforts,
			input.selectedEffort,
		);
		options.push({
			id: LAUNCH_EFFORT_OPTION_ID,
			label: effort.label,
			category: "thought_level",
			...effortOption,
		});
		// An effort belongs to that model, and a launch with no model pick may run another one
		// (Rust restores the pick remembered per agent), so the model goes with it. Only a catalog
		// model: a Rust create that fails goes to Node, which refuses a live-only one.
		const [modelOption] = options;
		if (
			modelOption &&
			reported &&
			isCuratedAgentModel(presetId, reported) &&
			!userPicked &&
			effortOption.currentValue !== AGENT_DEFAULT_OPTION_ID
		) {
			modelOption.currentValue = reported;
		}
	}
	const fast = rustChat ? liveFastOption(live) : undefined;
	if (fast) {
		options.push({
			...fast,
			id: LAUNCH_FAST_OPTION_ID,
			currentValue:
				launchFast(fast, input.selectedFast ?? null) ??
				fast.currentValue ??
				"off",
		});
	}
	return options;
}

/** The Fast value a launch sends: only one the user picked and the shown toggle offers. */
export function launchFast(
	fast: SessionConfigOption | undefined,
	selected: string | null,
): string | null {
	return fast?.options.some((choice) => choice.id === selected)
		? selected
		: null;
}

/** What a launch sends for the Fast toggle in `options`, which a picker without it lacks. */
export function launchFastPick(
	options: readonly SessionConfigOption[],
	selected: string | null,
): string | null {
	return launchFast(
		options.find((option) => option.id === LAUNCH_FAST_OPTION_ID),
		selected,
	);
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
