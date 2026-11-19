import type ExcelJS from "exceljs";
import type { CSSProperties } from "react";
import { utils } from "xlsx";
import { cellStyle, type ExcelStyle } from "../cellStyle";
import {
	type CellKind,
	cellKind,
	displayParts,
	displayText,
} from "../displayText";
import type { ThemePalette } from "../resolveColor";

export interface GridCell {
	address: string;
	row: number;
	col: number;
	text: string;
	fill?: [string, string];
	/** What the editor shows: a formula with "=", or the value. */
	input: string;
	kind: CellKind;
	numFmt?: string;
	style: CSSProperties;
	/** No explicit horizontal alignment: it follows the value's kind. */
	alignFromValue: boolean;
	colSpan: number;
	rowSpan: number;
	covered: boolean;
}

export interface GridColumn {
	index: number;
	name: string;
	width: number;
	hidden: boolean;
}

export interface GridRow {
	number: number;
	height: number;
	hidden: boolean;
	cells: GridCell[];
}

export interface GridImage {
	key: string;
	extension: string;
	data: Uint8Array;
	left: number;
	top: number;
	width: number;
	height: number;
}

export interface SheetGrid {
	name: string;
	columns: GridColumn[];
	rows: GridRow[];
	images: GridImage[];
	/** Rows or columns past the drawing limit were left out. */
	truncated: boolean;
}

const EMU_PER_PIXEL = 9525;
const DEFAULT_COLUMN_CHARS = 8.43;
const DEFAULT_ROW_POINTS = 15;

export function columnWidthPx(chars: number): number {
	return Math.round(chars * 7 + 5);
}

export function rowHeightPx(points: number): number {
	return Math.round((points * 4) / 3);
}

/** The text a cell's editor starts with. */
export function cellInput(cell: ExcelJS.Cell): string {
	if (cell.formula) return `=${cell.formula}`;
	const value = cell.value;
	if (value === null || value === undefined) return "";
	if (typeof value === "string") {
		return value.startsWith("=") || value.startsWith("'") ? `'${value}` : value;
	}
	if (typeof value === "number" || typeof value === "boolean") {
		return displayText(value, undefined);
	}
	return displayText(value, value instanceof Date ? cell.numFmt : undefined);
}

function emptyCell(row: number, col: number): GridCell {
	return {
		address: utils.encode_cell({ r: row - 1, c: col - 1 }),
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
	};
}

/** Lays a worksheet out the way Excel draws it, ready for the grid. */
export function buildSheetGrid(
	sheet: ExcelJS.Worksheet,
	workbook: ExcelJS.Workbook,
	palette: ThemePalette,
	{
		minRows = 60,
		minColumns = 15,
		extraRows = 20,
		extraColumns = 5,
		maxRows = 1000,
		maxColumns = 100,
	}: {
		minRows?: number;
		minColumns?: number;
		extraRows?: number;
		extraColumns?: number;
		maxRows?: number;
		maxColumns?: number;
	} = {},
): SheetGrid {
	const wantedRows = Math.max(sheet.rowCount + extraRows, minRows);
	const wantedColumns = Math.max(sheet.columnCount + extraColumns, minColumns);
	const rowTotal = Math.min(wantedRows, maxRows);
	const columnTotal = Math.min(wantedColumns, maxColumns);
	const defaultRowPoints =
		sheet.properties.defaultRowHeight ?? DEFAULT_ROW_POINTS;
	const defaultColumnChars =
		sheet.properties.defaultColWidth ?? DEFAULT_COLUMN_CHARS;

	const columns: GridColumn[] = Array.from({ length: columnTotal }, (_, i) => {
		const column = sheet.getColumn(i + 1);
		return {
			index: i + 1,
			name: utils.encode_col(i),
			width: columnWidthPx(column.width ?? defaultColumnChars),
			hidden: column.hidden === true,
		};
	});

	const rows: GridRow[] = [];
	for (let r = 1; r <= rowTotal; r++) {
		const row = sheet.findRow(r);
		const cells: GridCell[] = [];
		for (let c = 1; c <= columnTotal; c++) {
			const cell = sheet.findCell(r, c);
			if (!cell) {
				cells.push(emptyCell(r, c));
				continue;
			}
			const kind = cellKind(cell.value);
			const style = cell.style as ExcelStyle | undefined;
			cells.push({
				...emptyCell(r, c),
				...displayParts(cell.value, cell.numFmt),
				input: cellInput(cell),
				kind,
				numFmt: cell.numFmt || undefined,
				style: cellStyle(style, palette, kind),
				alignFromValue: !style?.alignment?.horizontal,
			});
		}
		rows.push({
			number: r,
			height: rowHeightPx(row?.height ?? defaultRowPoints),
			hidden: row?.hidden === true,
			cells,
		});
	}

	for (const reference of sheet.model.merges ?? []) {
		const range = utils.decode_range(reference);
		const anchor = rows[range.s.r]?.cells[range.s.c];
		if (!anchor) continue;
		const lastRow = Math.min(range.e.r, rows.length - 1);
		const lastColumn = Math.min(range.e.c, columns.length - 1);
		anchor.rowSpan = lastRow - range.s.r + 1;
		anchor.colSpan = lastColumn - range.s.c + 1;
		for (let r = range.s.r; r <= lastRow; r++) {
			for (let c = range.s.c; c <= lastColumn; c++) {
				const cell = rows[r]?.cells[c];
				if (cell && cell !== anchor) cell.covered = true;
			}
		}
	}

	const columnLeft = (index: number) => {
		let left = 0;
		for (let i = 0; i < index; i++) {
			const column = columns[i];
			left += column
				? column.hidden
					? 0
					: column.width
				: columnWidthPx(defaultColumnChars);
		}
		return left;
	};
	const rowTop = (index: number) => {
		let top = 0;
		for (let i = 0; i < index; i++) {
			const row = rows[i];
			top += row
				? row.hidden
					? 0
					: row.height
				: rowHeightPx(defaultRowPoints);
		}
		return top;
	};

	const images: GridImage[] = sheet.getImages().flatMap((image, index) => {
		const media = workbook.getImage(Number(image.imageId)) as {
			extension?: string;
			buffer?: ArrayBuffer | Uint8Array;
		};
		if (!media?.buffer) return [];
		const tl = image.range.tl;
		const br = image.range.br;
		const ext = (image.range as { ext?: { width: number; height: number } })
			.ext;
		const left =
			columnLeft(tl.nativeCol) + (tl.nativeColOff ?? 0) / EMU_PER_PIXEL;
		const top = rowTop(tl.nativeRow) + (tl.nativeRowOff ?? 0) / EMU_PER_PIXEL;
		const right = br
			? columnLeft(br.nativeCol) + (br.nativeColOff ?? 0) / EMU_PER_PIXEL
			: left + (ext?.width ?? 0);
		const bottom = br
			? rowTop(br.nativeRow) + (br.nativeRowOff ?? 0) / EMU_PER_PIXEL
			: top + (ext?.height ?? 0);
		return [
			{
				key: `${image.imageId}-${index}`,
				extension: media.extension ?? "png",
				data: new Uint8Array(media.buffer),
				left: Math.round(left),
				top: Math.round(top),
				width: Math.round(right - left),
				height: Math.round(bottom - top),
			},
		];
	});

	return {
		name: sheet.name,
		columns,
		rows,
		images,
		truncated: wantedRows > maxRows || wantedColumns > maxColumns,
	};
}
