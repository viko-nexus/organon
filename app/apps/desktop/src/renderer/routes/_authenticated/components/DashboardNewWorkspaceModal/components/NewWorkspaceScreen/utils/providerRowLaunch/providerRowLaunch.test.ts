import { describe, expect, it } from "bun:test";
import type { ProviderEntry } from "renderer/routes/_authenticated/utils/providerEntries";
import { fixedModelOptions, providerRowLaunch } from "./providerRowLaunch";

const CONFIGS = [
	{ id: "c-9", presetId: "claude", label: "9Router" },
	{
		id: "c-qwen",
		presetId: "claude",
		label: "Qwen Local",
		env: { ORGANON_PROVIDER_KEY: "acct-qwen" },
	},
	{ id: "c-claude", presetId: "claude", label: "Claude" },
	{ id: "c-codex", presetId: "codex", label: "Codex" },
];
const entry = (
	key: string,
	launch: ProviderEntry["launch"],
): ProviderEntry => ({
	key,
	label: key,
	iconId: "claude",
	launch,
	exhausted: false,
});
const ENTRIES = [
	entry("claude:/work", { presetId: "claude", account: "claude:/work" }),
	entry("9router:glm", { presetId: "claude", configId: "c-9", model: "glm" }),
	entry("custom:c-qwen", { presetId: "claude", configId: "c-qwen" }),
];
const CLAUDE_MODELS = [{ id: "opus", label: "Opus" }];

describe("providerRowLaunch", () => {
	it("starts a login row on the agent's own config, with its login", () => {
		const launch = providerRowLaunch(
			{
				key: "claude:/work",
				presetId: "claude",
				label: "Claude · work",
				models: CLAUDE_MODELS,
			},
			ENTRIES,
			CONFIGS,
		);
		expect(launch.configId).toBe("c-claude");
		expect(launch.entry?.launch?.account).toBe("claude:/work");
		expect(launch.fixedModels).toBeNull();
	});

	it("starts a 9Router upstream on 9Router with only its model", () => {
		const models = [{ id: "glm", label: "glm" }];
		const launch = providerRowLaunch(
			{
				key: "9router:glm",
				presetId: "claude",
				configId: "c-9",
				label: "9Router · GLM",
				models,
			},
			ENTRIES,
			CONFIGS,
		);
		expect(launch.configId).toBe("c-9");
		expect(launch.fixedModels).toEqual(models);
		expect(fixedModelOptions(models, "Model")).toEqual([
			{
				id: "model",
				label: "Model",
				category: "model",
				currentValue: "glm",
				options: models,
			},
		]);
	});

	it("never offers Claude's models on a custom provider without a model", () => {
		const launch = providerRowLaunch(
			{
				key: "custom:c-qwen",
				presetId: "claude",
				configId: "c-qwen",
				label: "Qwen Local",
				models: [],
			},
			ENTRIES,
			CONFIGS,
		);
		expect(launch.configId).toBe("c-qwen");
		expect(launch.fixedModels).toEqual([]);
		expect(fixedModelOptions([], "Model")).toEqual([]);
	});

	it("starts an agent the list does not name on its config", () => {
		expect(
			providerRowLaunch(
				{ key: "codex", presetId: "codex", label: "Codex", models: [] },
				ENTRIES,
				CONFIGS,
			),
		).toEqual({ configId: "c-codex", entry: undefined, fixedModels: null });
	});
});
