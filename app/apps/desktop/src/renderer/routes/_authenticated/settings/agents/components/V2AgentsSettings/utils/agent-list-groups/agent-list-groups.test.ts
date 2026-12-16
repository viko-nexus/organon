import { describe, expect, test } from "bun:test";
import {
	type BarPresetLike,
	buildAgentListRows,
	mergeSubsetOrder,
	planBarMove,
	primaryBarPreset,
	sameDragBucket,
} from "./agent-list-groups";

const agent = (id: string, presetId = "custom") => ({ id, presetId });

const preset = (
	id: string,
	agentId: string | undefined,
	tabOrder: number,
	pinnedToBar?: boolean,
): BarPresetLike => ({ id, agentId, tabOrder, pinnedToBar });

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
		expect(primaryBarPreset(agent("uuid-1", "claude"), presets)?.id).toBe("p1");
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

describe("buildAgentListRows", () => {
	const configs = [
		agent("claude", "claude"),
		agent("codex", "codex"),
		agent("amp", "amp"),
		agent("custom-1"),
	];
	const presets = [
		preset("pc", "claude", 0),
		preset("px", "codex", 1, false),
		preset("pa", "amp", 2),
		preset("script", undefined, 4),
	];

	test("lists providers shown in the bar first", () => {
		const rows = buildAgentListRows(configs, presets);
		expect(rows.map((row) => [row.config.id, row.shownInBar])).toEqual([
			["claude", true],
			["amp", true],
			["codex", false],
			["custom-1", false],
		]);
	});
});

describe("sameDragBucket", () => {
	test("only providers with the same bar visibility can swap", () => {
		const shown = { shownInBar: true };
		expect(sameDragBucket(shown, { ...shown })).toBe(true);
		expect(sameDragBucket(shown, { shownInBar: false })).toBe(false);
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
			agent("amp", "amp"),
			agent("claude", "claude"),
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
			agent("claude", "claude"),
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
			planBarMove(agent("gemini", "gemini"), agent("tester"), presets),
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
