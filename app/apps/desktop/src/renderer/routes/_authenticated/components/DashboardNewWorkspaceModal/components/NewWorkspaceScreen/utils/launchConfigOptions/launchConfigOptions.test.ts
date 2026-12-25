import { describe, expect, test } from "bun:test";
import {
	AGENT_DEFAULT_OPTION_ID,
	LAUNCH_EFFORT_OPTION_ID,
	LAUNCH_MODEL_OPTION_ID,
	launchConfigOptions,
	launchOptionValue,
	launchPick,
	liveLaunchConfigOptions,
} from "./launchConfigOptions";

const labels = {
	model: "Model",
	defaultModel: "Default model",
	effort: "Effort",
	defaultEffort: "Default effort",
};

describe("launchConfigOptions", () => {
	test("maps the catalog onto the picker's categories with a default first", () => {
		const options = launchConfigOptions({
			modelSupport: {
				presetId: "claude",
				modelFlag: "--model",
				models: [{ id: "opus", label: "Opus", group: "Latest" }],
			},
			selectedModel: "opus",
			efforts: [
				{ id: "low", label: "Low" },
				{ id: "high", label: "High" },
			],
			selectedEffort: null,
			labels,
		});
		expect(options.map((option) => option.category)).toEqual([
			"model",
			"thought_level",
		]);
		expect(options[0]?.currentValue).toBe("opus");
		expect(options[0]?.options.map((entry) => entry.id)).toEqual([
			AGENT_DEFAULT_OPTION_ID,
			"opus",
		]);
		expect(options[1]?.currentValue).toBe(AGENT_DEFAULT_OPTION_ID);
	});

	test("a remembered pick the catalog no longer offers shows as the default", () => {
		const [effort] = launchConfigOptions({
			modelSupport: undefined,
			selectedModel: null,
			efforts: [{ id: "low", label: "Low" }],
			selectedEffort: "xhigh",
			labels,
		});
		expect(effort?.currentValue).toBe(AGENT_DEFAULT_OPTION_ID);
	});

	test("omits what the agent has no catalog for", () => {
		expect(
			launchConfigOptions({
				modelSupport: undefined,
				selectedModel: null,
				efforts: [],
				selectedEffort: null,
				labels,
			}),
		).toEqual([]);
	});

	test("the default option reads back as null", () => {
		expect(launchOptionValue(AGENT_DEFAULT_OPTION_ID)).toBeNull();
		expect(launchOptionValue("opus")).toBe("opus");
	});
});

describe("liveLaunchConfigOptions", () => {
	// What Claude Code reported in a chat that ran its default model.
	const live = [
		{
			id: "model",
			label: "Model",
			category: "model",
			currentValue: "default",
			options: [
				{ id: "default", label: "Default (recommended)" },
				{ id: "opus", label: "Opus 5.5" },
				{ id: "opus[1m]", label: "Opus 5.5 (1M context)" },
				{ id: "sonnet", label: "Sonnet 5.5" },
			],
		},
		{
			id: "effort",
			label: "Thinking",
			category: "thought_level",
			currentValue: "high",
			options: [
				{ id: "low", label: "Low" },
				{ id: "high", label: "High" },
				{ id: "ultra", label: "Ultra" },
			],
		},
		{ id: "fast", label: "Fast", category: "fast", options: [] },
	];
	const pick = (selectedModel: string | null, selectedEffort: string | null) =>
		liveLaunchConfigOptions({
			live,
			presetId: "claude",
			selectedModel,
			selectedEffort,
			labels,
		});

	test("shows the live names, with the agent's default first", () => {
		const [model] = pick("opus", null) ?? [];
		expect(model?.label).toBe("Model");
		expect(model?.currentValue).toBe("opus");
		expect(model?.options).toEqual([
			{ id: AGENT_DEFAULT_OPTION_ID, label: "Default (recommended)" },
			{ id: "opus", label: "Opus 5.5" },
			{ id: "sonnet", label: "Sonnet 5.5" },
		]);
	});

	test("never offers a value outside the catalog, so no launch gets a live-only one", () => {
		for (const option of pick(null, null) ?? []) {
			for (const choice of option.options) {
				expect(["opus[1m]", "ultra", "default"]).not.toContain(choice.id);
			}
		}
	});

	test("shows the reported efforts only while their model is picked", () => {
		const options = pick(null, "high") ?? [];
		expect(options.map((option) => option.category)).toEqual([
			"model",
			"thought_level",
		]);
		expect(options[1]?.label).toBe("Thinking");
		expect(options[1]?.currentValue).toBe("high");
		expect(options[1]?.options.map((choice) => choice.id)).toEqual([
			AGENT_DEFAULT_OPTION_ID,
			"low",
			"high",
		]);
		expect(pick("sonnet", "high")?.map((option) => option.category)).toEqual([
			"model",
		]);
	});

	test("a launch sends only what the picker shows, never a stored pick the live list lacks", () => {
		// "haiku" and "max" are catalog ids this live list does not offer.
		const options = pick("haiku", "max") ?? [];
		expect(options[0]?.currentValue).toBe(AGENT_DEFAULT_OPTION_ID);
		expect(launchPick(options, LAUNCH_MODEL_OPTION_ID)).toBeNull();
		expect(launchPick(options, LAUNCH_EFFORT_OPTION_ID)).toBeNull();
		const shown = pick(null, "high") ?? [];
		expect(launchPick(shown, LAUNCH_MODEL_OPTION_ID)).toBeNull();
		expect(launchPick(shown, LAUNCH_EFFORT_OPTION_ID)).toBe("high");
		expect(launchPick(pick("opus", null) ?? [], LAUNCH_MODEL_OPTION_ID)).toBe(
			"opus",
		);
	});

	test("keeps to the catalog when nothing live is launchable", () => {
		expect(
			liveLaunchConfigOptions({
				live: [],
				presetId: "claude",
				selectedModel: null,
				selectedEffort: null,
				labels,
			}),
		).toBeNull();
		expect(
			liveLaunchConfigOptions({
				live: [
					{
						id: "model",
						label: "Model",
						category: "model",
						options: [{ id: "opus[1m]", label: "Opus (1M)" }],
					},
				],
				presetId: "claude",
				selectedModel: null,
				selectedEffort: null,
				labels,
			}),
		).toBeNull();
	});
});
