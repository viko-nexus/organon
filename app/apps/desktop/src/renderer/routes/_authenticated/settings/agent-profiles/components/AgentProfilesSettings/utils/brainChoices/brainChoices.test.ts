import { describe, expect, test } from "bun:test";
import { brainChoices } from "./brainChoices";

const config = (id: string, presetId: string, extra = {}) => ({
	id,
	presetId,
	label: id,
	parentId: null,
	env: {},
	...extra,
});

describe("brainChoices", () => {
	const configs = [
		config("claude-1", "claude"),
		config("role-1", "claude", { parentId: "claude-1" }),
		config("custom-1", "claude", { env: { ORGANON_PROVIDER_KEY: "a" } }),
		config("amp-1", "amp"),
	];
	const opens = (presetId: string) => presetId !== "amp";

	test("providers are chat configs without roles, custom providers included", () => {
		expect(
			brainChoices(configs, opens, null, null).providers.map((p) => p.id),
		).toEqual(["claude-1", "custom-1"]);
	});

	test("a preset provider offers its models and efforts; a custom one offers none", () => {
		const claude = brainChoices(configs, opens, "claude-1", null);
		expect(claude.models.length).toBeGreaterThan(0);
		expect(claude.efforts.length).toBeGreaterThan(0);
		const custom = brainChoices(configs, opens, "custom-1", null);
		expect(custom.models).toEqual([]);
		expect(custom.efforts).toEqual([]);
	});
});
