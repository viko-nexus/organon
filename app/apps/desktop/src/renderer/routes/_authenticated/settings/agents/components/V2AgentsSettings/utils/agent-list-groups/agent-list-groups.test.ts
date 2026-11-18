import { describe, expect, test } from "bun:test";
import {
	type BarPresetLike,
	groupAgentConfigs,
	isRoleAgent,
	mergeSubsetOrder,
	planBarMove,
	primaryBarPreset,
	sameDragBucket,
} from "./agent-list-groups";

const agent = (id: string, args: string[] = [], presetId = "custom") => ({
	id,
	presetId,
	args,
});

const preset = (
	id: string,
	agentId: string | undefined,
	tabOrder: number,
	pinnedToBar?: boolean,
): BarPresetLike => ({ id, agentId, tabOrder, pinnedToBar });

describe("isRoleAgent", () => {
	test("recognises --agent as a separate arg or with =", () => {
		expect(isRoleAgent({ args: ["--agent", "tester"] })).toBe(true);
		expect(isRoleAgent({ args: ["--agent=tester"] })).toBe(true);
	});

	test("does not treat other flags as roles", () => {
		expect(isRoleAgent({ args: ["--dangerously-skip-permissions"] })).toBe(
			false,
		);
		expect(isRoleAgent({ args: ["--agents", "{}"] })).toBe(false);
	});
});

describe("primaryBarPreset", () => {
	test("picks the first visible linked preset in bar order", () => {
		const presets = [
			preset("p1", "a", 5),
			preset("p2", "a", 2, false),
			preset("p3", "a", 3),
		];
		expect(primaryBarPreset(agent("a"), presets)?.id).toBe("p3");
	});

	test("matches older rows linked by built-in preset id", () => {
		const presets = [preset("p1", "claude", 0)];
		expect(primaryBarPreset(agent("uuid-1", [], "claude"), presets)?.id).toBe(
			"p1",
		);
	});

	test("is null when every linked preset is hidden or none exists", () => {
		expect(primaryBarPreset(agent("a"), [preset("p1", "a", 0, false)])).toBe(
			null,
		);
		expect(primaryBarPreset(agent("a"), [preset("p1", undefined, 0)])).toBe(
			null,
		);
	});
});

describe("groupAgentConfigs", () => {
	const configs = [
		agent("claude", [], "claude"),
		agent("codex", [], "codex"),
		agent("amp", [], "amp"),
		agent("dev", ["--agent", "developer"]),
		agent("tester", ["--agent", "tester"]),
		agent("product", ["--agent", "product"]),
	];
	const presets = [
		preset("pc", "claude", 0),
		preset("px", "codex", 1, false),
		preset("pt", "tester", 2),
		preset("pd", "dev", 3),
		preset("script", undefined, 4),
	];

	test("puts role agents in their own group", () => {
		const groups = groupAgentConfigs(configs, presets);
		expect(groups.roles.map((row) => row.config.id)).toEqual([
			"tester",
			"dev",
			"product",
		]);
		expect(groups.providers.map((row) => row.config.id)).toEqual([
			"claude",
			"codex",
			"amp",
		]);
	});

	test("shown agents come first in bar order, hidden ones keep config order", () => {
		const groups = groupAgentConfigs(configs, presets);
		expect(groups.roles.map((row) => [row.config.id, row.shownInBar])).toEqual([
			["tester", true],
			["dev", true],
			["product", false],
		]);
		expect(
			groups.providers.map((row) => [row.config.id, row.shownInBar]),
		).toEqual([
			["claude", true],
			["codex", false],
			["amp", false],
		]);
	});
});

describe("sameDragBucket", () => {
	test("allows drags only within the same group and visibility", () => {
		const shownRole = { group: "roles" as const, shownInBar: true };
		expect(sameDragBucket(shownRole, { ...shownRole })).toBe(true);
		expect(sameDragBucket(shownRole, { ...shownRole, shownInBar: false })).toBe(
			false,
		);
		expect(
			sameDragBucket(shownRole, { ...shownRole, group: "providers" }),
		).toBe(false);
	});
});

describe("planBarMove", () => {
	const presets = [
		preset("pc", "claude", 0),
		preset("px", "codex", 1),
		preset("pt", "tester", 2),
		preset("pg", "grok", 3),
		preset("script", undefined, 4),
		preset("pa", "amp", 5),
	];

	test("moves one agent up without reordering the others", () => {
		const updates = planBarMove(
			agent("amp", [], "amp"),
			agent("claude", [], "claude"),
			presets,
		);
		const order = [...presets]
			.map((p) => ({
				...p,
				tabOrder:
					updates.find((u) => u.presetId === p.id)?.tabOrder ?? p.tabOrder,
			}))
			.sort((a, b) => a.tabOrder - b.tabOrder)
			.map((p) => p.id);
		expect(order).toEqual(["pa", "pc", "px", "pt", "pg", "script"]);
	});

	test("moving down places the agent after the target", () => {
		const updates = planBarMove(
			agent("claude", [], "claude"),
			agent("tester"),
			presets,
		);
		expect(updates).toEqual([
			{ presetId: "px", tabOrder: 0 },
			{ presetId: "pt", tabOrder: 1 },
			{ presetId: "pc", tabOrder: 2 },
		]);
	});

	test("does nothing when either agent is not in the bar", () => {
		expect(
			planBarMove(agent("gemini", [], "gemini"), agent("tester"), presets),
		).toEqual([]);
	});
});

describe("mergeSubsetOrder", () => {
	test("reorders the subset inside the positions it held", () => {
		expect(mergeSubsetOrder(["a", "b", "c", "d", "e"], ["d", "b"])).toEqual([
			"a",
			"d",
			"c",
			"b",
			"e",
		]);
	});
});
