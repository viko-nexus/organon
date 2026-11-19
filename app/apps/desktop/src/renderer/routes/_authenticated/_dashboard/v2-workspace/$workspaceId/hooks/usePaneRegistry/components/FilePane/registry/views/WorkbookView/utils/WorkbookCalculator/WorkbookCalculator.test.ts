import { afterEach, describe, expect, it } from "bun:test";
import { WorkbookCalculator } from "./WorkbookCalculator";

let calculator: WorkbookCalculator | undefined;
afterEach(() => calculator?.destroy());

function boq() {
	calculator = WorkbookCalculator.fromSheets([
		{
			name: "BoQ",
			cells: [
				{ row: 3, col: 2, value: 42723 },
				{ row: 3, col: 3, value: 6600 },
				{ row: 3, col: 4, formula: "B3*C3" },
				{ row: 4, col: 2, value: 42723 },
				{ row: 4, col: 3, value: 8600 },
				{ row: 4, col: 4, formula: "B4*C4" },
				{ row: 5, col: 4, formula: "SUM(D3:D4)" },
			],
		},
		{ name: "Summary Sheet", cells: [{ row: 1, col: 1, formula: "BoQ!D5*2" }] },
	]);
	return calculator;
}

describe("WorkbookCalculator", () => {
	it("calculates the workbook's formulas", () => {
		const calc = boq();
		expect(calc.value("BoQ", 3, 4)).toBe(281971800);
		expect(calc.value("BoQ", 5, 4)).toBe(649389600);
		expect(calc.value("Summary Sheet", 1, 1)).toBe(1298779200);
	});

	it("recalculates dependents after an edit", () => {
		const calc = boq();
		calc.set("BoQ", 3, 3, { kind: "number", value: 7000 });
		expect(calc.value("BoQ", 3, 4)).toBe(299061000);
		expect(calc.value("BoQ", 5, 4)).toBe(666478800);
		calc.set("BoQ", 4, 4, { kind: "formula", formula: "B4*C4*2" });
		expect(calc.value("BoQ", 4, 4)).toBe(734835600);
		calc.set("BoQ", 3, 3, { kind: "empty" });
		expect(calc.value("BoQ", 3, 4)).toBe(0);
	});

	it("reports errors, and marks functions it does not know", () => {
		const calc = boq();
		calc.set("BoQ", 6, 1, { kind: "formula", formula: "1/0" });
		expect(calc.value("BoQ", 6, 1)).toEqual({ error: "#DIV/0!" });
		calc.set("BoQ", 7, 1, { kind: "formula", formula: "NOTAFUNCTION(1)" });
		expect(calc.value("BoQ", 7, 1)).toEqual({
			error: "#NAME?",
			unknownFunction: true,
		});
	});
});
