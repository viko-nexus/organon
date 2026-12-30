import { describe, expect, test } from "bun:test";
import {
	AGENT_DEFAULT_OPTION_ID,
	LAUNCH_EFFORT_OPTION_ID,
	LAUNCH_FAST_OPTION_ID,
	LAUNCH_MODEL_OPTION_ID,
	launchConfigOptions,
	launchFastPick,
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
		{
			id: "fast",
			label: "Fast mode",
			category: "model_config",
			currentValue: "off",
			options: [
				{ id: "on", label: "On" },
				{ id: "off", label: "Off" },
			],
		},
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

	// A launch that starts in Rust's chat create (step 1d-4), or one an attachment or a start mode
	// sends to Node afterwards.
	const launch = (
		rustChat: boolean,
		picks: {
			model?: string | null;
			effort?: string | null;
			fast?: string | null;
		},
	) => {
		const options =
			liveLaunchConfigOptions({
				live,
				presetId: "claude",
				selectedModel: picks.model ?? null,
				selectedEffort: picks.effort ?? null,
				selectedFast: picks.fast ?? null,
				rustChat,
				labels,
			}) ?? [];
		return {
			options,
			model: launchPick(options, LAUNCH_MODEL_OPTION_ID),
			effort: launchPick(options, LAUNCH_EFFORT_OPTION_ID),
			fast: launchFastPick(options, picks.fast ?? null),
		};
	};

	test("a launch that starts in Rust offers the live-only models, efforts and Fast", () => {
		const { options } = launch(true, {});
		expect(options.map((option) => option.id)).toEqual([
			LAUNCH_MODEL_OPTION_ID,
			LAUNCH_EFFORT_OPTION_ID,
			LAUNCH_FAST_OPTION_ID,
		]);
		expect(options[0]?.options.map((choice) => choice.id)).toEqual([
			AGENT_DEFAULT_OPTION_ID,
			"opus",
			"opus[1m]",
			"sonnet",
		]);
		expect(options[1]?.options.map((choice) => choice.id)).toContain("ultra");
		expect(options[2]?.currentValue).toBe("off");
		expect(launch(true, { model: "opus[1m]", fast: "on" })).toMatchObject({
			model: "opus[1m]",
			fast: "on",
		});
		expect(launch(true, { effort: "ultra" }).effort).toBe("ultra");
	});

	test("an untouched Fast toggle shows the agent's state and launches as no pick", () => {
		const { options, fast } = launch(true, {});
		expect(options[2]?.currentValue).toBe("off");
		expect(fast).toBeNull();
		expect(launch(true, { fast: "turbo" }).fast).toBeNull();
	});

	test("once the launch would go to Node, its live-only picks launch as no pick", () => {
		const picks = { model: "opus[1m]", effort: "ultra", fast: "on" };
		const { options, ...sent } = launch(false, picks);
		expect(options.map((option) => option.id)).not.toContain(
			LAUNCH_FAST_OPTION_ID,
		);
		expect(options[0]?.currentValue).toBe(AGENT_DEFAULT_OPTION_ID);
		expect(sent).toEqual({ model: null, effort: null, fast: null });
		// A catalog pick still launches.
		expect(launch(false, { ...picks, model: "opus" }).model).toBe("opus");
	});

	test("an agent with no default model of its own shows its efforts for the model it runs", () => {
		// What Antigravity reported (agy-acp, 2026-12-30): no "default" model id, so a launch
		// with no model pick runs the reported (and remembered) model.
		const agy = [
			{
				id: "model",
				label: "Model",
				category: "model",
				currentValue: "gemini-4-hydrogen",
				options: [
					{ id: "gemini-helium", label: "Gemini Helium" },
					{ id: "gemini-4-hydrogen", label: "Gemini Hydrogen" },
				],
			},
			{
				id: "thought_level",
				label: "Thinking Level",
				category: "thought_level",
				currentValue: "medium",
				options: [
					{ id: "low", label: "Low" },
					{ id: "high", label: "High" },
				],
			},
		];
		const agyPick = (selectedModel: string | null) =>
			liveLaunchConfigOptions({
				live: agy,
				presetId: "agy",
				selectedModel,
				selectedEffort: "high",
				rustChat: true,
				labels,
			}) ?? [];
		const options = agyPick(null);
		expect(options.map((option) => option.id)).toEqual([
			LAUNCH_MODEL_OPTION_ID,
			LAUNCH_EFFORT_OPTION_ID,
		]);
		expect(options[1]?.label).toBe("Thinking Level");
		expect(launchPick(options, LAUNCH_MODEL_OPTION_ID)).toBeNull();
		expect(launchPick(options, LAUNCH_EFFORT_OPTION_ID)).toBe("high");
		// Another model's efforts were not reported.
		expect(agyPick("gemini-helium").map((option) => option.id)).toEqual([
			LAUNCH_MODEL_OPTION_ID,
		]);
	});
});
