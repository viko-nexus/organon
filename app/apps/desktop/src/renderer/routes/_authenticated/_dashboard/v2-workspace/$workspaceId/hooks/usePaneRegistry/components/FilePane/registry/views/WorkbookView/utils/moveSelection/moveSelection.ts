import type { SheetGrid } from "../buildSheetGrid";

export interface CellPosition {
	row: number;
	col: number;
}

export type MoveDirection = "up" | "down" | "left" | "right" | "none";

/** The anchor cell of the merge that covers a position, or the cell itself. */
export function anchorOf(
	grid: SheetGrid,
	row: number,
	col: number,
): CellPosition {
	for (let r = row; r >= 1; r--) {
		for (let c = col; c >= 1; c--) {
			const cell = grid.rows[r - 1]?.cells[c - 1];
			if (!cell || cell.covered) continue;
			if (r + cell.rowSpan - 1 >= row && c + cell.colSpan - 1 >= col) {
				return { row: r, col: c };
			}
		}
	}
	return { row, col };
}

/** The cell the selection lands on after a move, skipping hidden lines. */
export function moveSelection(
	grid: SheetGrid,
	from: CellPosition,
	direction: MoveDirection,
): CellPosition {
	const anchor = grid.rows[from.row - 1]?.cells[from.col - 1];
	let { row, col } = from;
	const lastRow = grid.rows.length;
	const lastCol = grid.columns.length;
	do {
		if (direction === "down")
			row += anchor && row === from.row ? anchor.rowSpan : 1;
		else if (direction === "up") row -= 1;
		else if (direction === "right")
			col += anchor && col === from.col ? anchor.colSpan : 1;
		else if (direction === "left") col -= 1;
		else return from;
		if (row < 1 || col < 1 || row > lastRow || col > lastCol) return from;
	} while (grid.rows[row - 1]?.hidden || grid.columns[col - 1]?.hidden);
	return anchorOf(grid, row, col);
}
