import { describe, expect, test } from "bun:test";
import {
	BRAIN_DEFAULT_PROVIDER,
	brainOptionPatch,
	brainPicker,
	brainProviderPatch,
} from "./brainPicker";

const config = (id: string, presetId: string, extra = {}) => ({
	id,
	presetId,
	label: id,
	env: {},
	...extra,
});
const configs = [
	config("claude-1", "claude"),
	config("custom-1", "claude", { env: { ORGANON_PROVIDER_KEY: "a" } }),
	config("amp-1", "amp"),
];
const labels = {
	model: "Model",
	defaultModel: "Default",
	effort: "Effort",
	defaultEffort: "Default",
	defaultProvider: "Default",
	unavailable: (id: string) => `${id} (not available)`,
};
const pick = (
	provider: string | null,
	model: string | null = null,
	effort: string | null = null,
) =>
	brainPicker({
		configs,
		opensAsChat: (presetId) => presetId !== "amp",
		provider,
		model,
		effort,
		labels,
	});

describe("brainPicker", () => {
	test("a tab per chat provider after the default; a custom one offers no models", () => {
		const { agents, currentKey, configOptions } = pick(null);
		expect(agents.map((agent) => agent.key)).toEqual([
			BRAIN_DEFAULT_PROVIDER,
			"claude-1",
			"custom-1",
		]);
		expect(agents[1]?.models.length).toBeGreaterThan(0);
		expect(agents[2]?.models).toEqual([]);
		expect(currentKey).toBe(BRAIN_DEFAULT_PROVIDER);
		expect(configOptions).toEqual([]);
	});

	test("the provider's catalog models and efforts, as the new-workspace picker names them", () => {
		const { configOptions } = pick("claude-1", "opus", "high");
		expect(configOptions.map((option) => option.currentValue)).toEqual([
			"opus",
			"high",
		]);
		expect(configOptions[0]?.options.map((o) => o.id)).toContain("opus");
		expect(pick("custom-1").configOptions).toEqual([]);
	});

	test("a stored value the list lacks stays shown and picked", () => {
		const { configOptions } = pick("claude-1", "gone-model");
		expect(configOptions[0]?.currentValue).toBe("gone-model");
		expect(configOptions[0]?.options.at(-1)).toEqual({
			id: "gone-model",
			label: "gone-model (not available)",
		});
		// With no list: a model on a custom provider, an effort the catalog has none of.
		const custom = pick("custom-1", "my-model", "turbo").configOptions;
		expect(custom.map((option) => [option.id, option.currentValue])).toEqual([
			["model", "my-model"],
			["effort", "turbo"],
		]);
		expect(custom[0]?.options).toEqual([
			{ id: "my-model", label: "my-model (not available)" },
		]);
		const gone = pick("deleted-1");
		expect(gone.currentKey).toBe("deleted-1");
		expect(gone.agents.at(-1)?.label).toBe("deleted-1 (not available)");
	});

	test("the save rules of the Brain dropdowns", () => {
		expect(brainProviderPatch("claude-1", null)).toEqual({
			provider: "claude-1",
			model: null,
			reasoningEffort: null,
			providerAccountId: null,
		});
		expect(brainProviderPatch(BRAIN_DEFAULT_PROVIDER, null).provider).toBe(
			null,
		);
		expect(brainProviderPatch("claude-1", { id: "opus" }).model).toBe("opus");
		expect(brainOptionPatch("model", "opus")).toEqual({
			model: "opus",
			reasoningEffort: null,
		});
		expect(brainOptionPatch("model", "__agent_default__")).toEqual({
			model: null,
			reasoningEffort: null,
		});
		expect(brainOptionPatch("effort", "high")).toEqual({
			reasoningEffort: "high",
		});
		expect(brainOptionPatch("fast", "on")).toBeNull();
	});
});
