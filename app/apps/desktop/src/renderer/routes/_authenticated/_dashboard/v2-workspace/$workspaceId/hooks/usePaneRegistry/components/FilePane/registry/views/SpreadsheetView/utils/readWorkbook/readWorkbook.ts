import { type CellObject, read, utils, type WorkSheet } from "xlsx";

export interface SheetCell {
	/** A1-style address, such as "C2". */
	address: string;
	text: string;
	numeric: boolean;
	colSpan: number;
	rowSpan: number;
	/** Hidden under a merged cell that starts above or to the left. */
	covered: boolean;
}

export interface SheetColumn {
	name: string;
	width: number;
}

export interface SheetRow {
	/** One-based, as Excel numbers rows. */
	number: number;
	cells: SheetCell[];
}

export interface SheetModel {
	name: string;
	columns: SheetColumn[];
	rows: SheetRow[];
	rowCount: number;
	columnCount: number;
}

const DEFAULT_COLUMN_WIDTH = 80;

function columnWidth(sheet: WorkSheet, column: number): number {
	const info = sheet["!cols"]?.[column];
	if (info?.wpx) return info.wpx;
	if (info?.wch) return Math.round(info.wch * 7 + 5);
	return DEFAULT_COLUMN_WIDTH;
}

function cellText(cell: CellObject | undefined): string {
	if (!cell || cell.t === "z") return "";
	return utils.format_cell(cell);
}

function emptySheet(name: string): SheetModel {
	return { name, columns: [], rows: [], rowCount: 0, columnCount: 0 };
}

function readSheet(
	name: string,
	sheet: WorkSheet,
	maxRows: number,
	maxColumns: number,
): SheetModel {
	const ref = sheet["!ref"];
	if (!ref) {
		return emptySheet(name);
	}
	// Rows and columns count from A1, as Excel numbers them.
	const range = utils.decode_range(ref);
	const rowCount = range.e.r + 1;
	const columnCount = range.e.c + 1;
	const shownRows = Math.min(rowCount, maxRows);
	const shownColumns = Math.min(columnCount, maxColumns);

	const rows: SheetRow[] = [];
	for (let r = 0; r < shownRows; r++) {
		const cells: SheetCell[] = [];
		for (let c = 0; c < shownColumns; c++) {
			const address = utils.encode_cell({ r, c });
			const cell = sheet[address] as CellObject | undefined;
			cells.push({
				address,
				text: cellText(cell),
				numeric: cell?.t === "n",
				colSpan: 1,
				rowSpan: 1,
				covered: false,
			});
		}
		rows.push({ number: r + 1, cells });
	}

	for (const merge of sheet["!merges"] ?? []) {
		const anchor = rows[merge.s.r]?.cells[merge.s.c];
		if (!anchor) continue;
		const lastRow = Math.min(merge.e.r, shownRows - 1);
		const lastColumn = Math.min(merge.e.c, shownColumns - 1);
		anchor.rowSpan = lastRow - merge.s.r + 1;
		anchor.colSpan = lastColumn - merge.s.c + 1;
		for (let r = merge.s.r; r <= lastRow; r++) {
			for (let c = merge.s.c; c <= lastColumn; c++) {
				const cell = rows[r]?.cells[c];
				if (cell && cell !== anchor) cell.covered = true;
			}
		}
	}

	return {
		name,
		columns: Array.from({ length: shownColumns }, (_, c) => ({
			name: utils.encode_col(c),
			width: columnWidth(sheet, c),
		})),
		rows,
		rowCount,
		columnCount,
	};
}

/** Reads a workbook, or csv/tsv text, into what the spreadsheet view draws. */
export function readWorkbook(
	content: Uint8Array | string,
	{
		maxRows = 2000,
		maxColumns = 200,
		delimiter,
	}: { maxRows?: number; maxColumns?: number; delimiter?: string } = {},
): SheetModel[] {
	const workbook = read(content, {
		type: typeof content === "string" ? "string" : "array",
		// Column widths are only read with cell styles.
		cellStyles: true,
		...(delimiter ? { FS: delimiter } : {}),
	});
	return workbook.SheetNames.map((name) => {
		const sheet = workbook.Sheets[name];
		return sheet
			? readSheet(name, sheet, maxRows, maxColumns)
			: emptySheet(name);
	});
}
