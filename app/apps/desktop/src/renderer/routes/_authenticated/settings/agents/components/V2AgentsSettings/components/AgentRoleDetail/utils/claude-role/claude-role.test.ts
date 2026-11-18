import { describe, expect, it } from "bun:test";
import { skillRows } from "./claude-role";

describe("skillRows", () => {
	const installed = [
		{ name: "dataviz" },
		{ name: "superpowers:brainstorming" },
	];

	it("lists selected skills first, including ones not installed", () => {
		expect(skillRows(installed, ["security-review", "dataviz"], "")).toEqual([
			{ name: "security-review", checked: true },
			{ name: "dataviz", checked: true },
			{ name: "superpowers:brainstorming", checked: false },
		]);
	});

	it("filters by name, ignoring case", () => {
		expect(skillRows(installed, [], "BRAIN")).toEqual([
			{ name: "superpowers:brainstorming", checked: false },
		]);
	});
});
