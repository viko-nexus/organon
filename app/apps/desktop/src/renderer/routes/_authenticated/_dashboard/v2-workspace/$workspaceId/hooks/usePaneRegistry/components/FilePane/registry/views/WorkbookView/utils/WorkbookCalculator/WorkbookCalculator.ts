import {
	DetailedCellError,
	HyperFormula,
	type RawCellContent,
} from "hyperformula";
import { shownValue } from "../displayText";
import type { CellInput } from "../parseInput";

export type CalcValue =
	| number
	| string
	| boolean
	| null
	| { error: string; unknownFunction?: true };

export interface CalcSheet {
	name: string;
	cells: { row: number; col: number; formula?: string; value?: unknown }[];
}

const EXCEL_EPOCH_DAYS = 25569;

function rawValue(value: unknown): RawCellContent {
	const shown = shownValue(value);
	if (shown === null || shown === undefined) return null;
	if (shown instanceof Date) {
		return shown.getTime() / 86_400_000 + EXCEL_EPOCH_DAYS;
	}
	if (typeof shown === "object") return shown.error;
	if (typeof shown === "string" && /^[='"]/.test(shown)) return `'${shown}`;
	return shown;
}

function rawInput(input: CellInput): RawCellContent {
	switch (input.kind) {
		case "empty":
			return null;
		case "formula":
			return `=${input.formula}`;
		case "text":
			return rawValue(input.value);
		default:
			return input.value;
	}
}

/** Recalculates a workbook's formulas with HyperFormula as cells change. */
export class WorkbookCalculator {
	private constructor(private readonly engine: HyperFormula) {}

	static fromSheets(sheets: CalcSheet[]): WorkbookCalculator {
		const data: Record<string, RawCellContent[][]> = {};
		for (const sheet of sheets) {
			const rows: RawCellContent[][] = [];
			for (const cell of sheet.cells) {
				const row = rows[cell.row - 1] ?? [];
				row[cell.col - 1] = cell.formula
					? `=${cell.formula}`
					: rawValue(cell.value);
				rows[cell.row - 1] = row;
			}
			data[sheet.name] = Array.from(rows, (row) =>
				Array.from(row ?? [], (value) => value ?? null),
			);
		}
		return new WorkbookCalculator(
			HyperFormula.buildFromSheets(data, { licenseKey: "gpl-v3" }),
		);
	}

	set(sheet: string, row: number, col: number, input: CellInput): void {
		const id = this.engine.getSheetId(sheet);
		if (id === undefined) return;
		this.engine.setCellContents({ sheet: id, row: row - 1, col: col - 1 }, [
			[rawInput(input)],
		]);
	}

	value(sheet: string, row: number, col: number): CalcValue | undefined {
		const id = this.engine.getSheetId(sheet);
		if (id === undefined) return undefined;
		const value = this.engine.getCellValue({
			sheet: id,
			row: row - 1,
			col: col - 1,
		});
		if (value instanceof DetailedCellError) {
			return value.type === "NAME"
				? { error: value.value, unknownFunction: true }
				: { error: value.value };
		}
		return value;
	}

	destroy(): void {
		this.engine.destroy();
	}
}
