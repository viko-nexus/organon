import { describe, expect, it } from "bun:test";
import type { GridCell, SheetGrid } from "../buildSheetGrid";
import { moveSelection } from "./moveSelection";

function cell(
	row: number,
	col: number,
	extra: Partial<GridCell> = {},
): GridCell {
	return {
		address: `${row}:${col}`,
		row,
		col,
		text: "",
		input: "",
		kind: "empty",
		style: {},
		alignFromValue: true,
		colSpan: 1,
		rowSpan: 1,
		covered: false,
		...extra,
	};
}

// A1:C1 merged; column B hidden.
const grid: SheetGrid = {
	name: "S",
	images: [],
	truncated: false,
	columns: ["A", "B", "C", "D"].map((name, i) => ({
		index: i + 1,
		name,
		width: 64,
		hidden: name === "B",
	})),
	rows: [1, 2, 3].map((row) => ({
		number: row,
		height: 20,
		hidden: false,
		cells: [1, 2, 3, 4].map((col) =>
			row === 1 && col === 1
				? cell(1, 1, { colSpan: 3 })
				: cell(row, col, { covered: row === 1 && col <= 3 }),
		),
	})),
};

describe("moveSelection", () => {
	it("steps over a merged cell and lands on its anchor when moving into it", () => {
		expect(moveSelection(grid, { row: 1, col: 1 }, "right")).toEqual({
			row: 1,
			col: 4,
		});
		expect(moveSelection(grid, { row: 1, col: 4 }, "left")).toEqual({
			row: 1,
			col: 1,
		});
		expect(moveSelection(grid, { row: 2, col: 3 }, "up")).toEqual({
			row: 1,
			col: 1,
		});
	});

	it("skips hidden columns and stops at the edges", () => {
		expect(moveSelection(grid, { row: 2, col: 1 }, "right")).toEqual({
			row: 2,
			col: 3,
		});
		expect(moveSelection(grid, { row: 3, col: 1 }, "down")).toEqual({
			row: 3,
			col: 1,
		});
		expect(moveSelection(grid, { row: 2, col: 1 }, "left")).toEqual({
			row: 2,
			col: 1,
		});
	});
});
