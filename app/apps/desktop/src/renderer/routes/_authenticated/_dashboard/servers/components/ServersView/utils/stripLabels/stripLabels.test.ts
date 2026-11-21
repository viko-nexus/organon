import { describe, expect, test } from "bun:test";
import { stripLabels } from "./stripLabels";

describe("stripLabels", () => {
	test("gives every server a short label of its own", () => {
		const labels = stripLabels([
			"mankop-app",
			"inventaset-app",
			"forecastinn",
			"doasas",
			"doasas4",
			"doasas6",
			"doasas-deploy",
			"trahku",
			"chronicle-hermes-pm",
			"chronicle-hermes-pnc",
		]);
		expect(labels).toEqual({
			"mankop-app": "MA",
			"inventaset-app": "IA",
			forecastinn: "FO",
			doasas: "DO",
			doasas4: "D4",
			doasas6: "D6",
			"doasas-deploy": "DD",
			trahku: "TR",
			"chronicle-hermes-pm": "CPM",
			"chronicle-hermes-pnc": "CPN",
		});
		expect(new Set(Object.values(labels)).size).toBe(10);
	});

	test("numbers what is still alike", () => {
		expect(stripLabels(["ab", "ab-b", "abc"])).toEqual({
			ab: "AB",
			"ab-b": "AB2",
			abc: "AB3",
		});
	});
});
