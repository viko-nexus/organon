import { describe, expect, it } from "bun:test";
import type { GridCell } from "../buildSheetGrid";
import { cellDisplay, inputText } from "./cellDisplay";

const base: GridCell = {
	address: "D3",
	row: 3,
	col: 4,
	text: "281,971,800",
	input: "=B3*C3",
	kind: "number",
	numFmt: "#,##0",
	style: {},
	alignFromValue: true,
	colSpan: 1,
	rowSpan: 1,
	covered: false,
};

describe("cellDisplay", () => {
	it("shows the file's value when nothing was edited", () => {
		expect(cellDisplay(base, undefined, undefined)).toEqual({
			text: "281,971,800",
			input: "=B3*C3",
			kind: "number",
		});
	});

	it("shows a recalculated formula in the cell's number format", () => {
		expect(cellDisplay(base, undefined, () => 299061000).text).toBe(
			"299,061,000",
		);
	});

	it("keeps an accounting fill when a formula is recalculated", () => {
		const shown = cellDisplay(
			{ ...base, numFmt: '_("Rp"* #,##0_)' },
			undefined,
			() => 299061000,
		);
		expect(shown.fill).toEqual(["Rp", "299,061,000"]);
	});

	it("keeps the file's result for a function the calculator does not know", () => {
		expect(
			cellDisplay(base, undefined, () => ({
				error: "#NAME?",
				unknownFunction: true,
			})).text,
		).toBe("281,971,800");
	});

	it("shows an edited value and the text its editor starts with", () => {
		const shown = cellDisplay(
			{ ...base, input: "6600", text: "6,600" },
			{ kind: "number", value: 7000 },
			undefined,
		);
		expect(shown).toEqual({ text: "7,000", input: "7000", kind: "number" });
		expect(cellDisplay(base, { kind: "empty" }, undefined).text).toBe("");
	});
});

describe("inputText", () => {
	it("writes each input back as the user would type it", () => {
		expect(inputText({ kind: "formula", formula: "SUM(A1:A2)" })).toBe(
			"=SUM(A1:A2)",
		);
		expect(inputText({ kind: "boolean", value: false })).toBe("FALSE");
		expect(inputText({ kind: "text", value: "=not a formula" })).toBe(
			"'=not a formula",
		);
		expect(inputText({ kind: "empty" })).toBe("");
	});
});
