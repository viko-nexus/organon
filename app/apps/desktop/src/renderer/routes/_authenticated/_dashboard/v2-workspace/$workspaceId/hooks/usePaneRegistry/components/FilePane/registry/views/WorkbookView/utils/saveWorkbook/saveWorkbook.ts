import ExcelJS from "exceljs";
import { normalizeWorkbookPackage } from "../normalizeWorkbookPackage";
import type { CellInput } from "../parseInput";
import type { CalcValue } from "../WorkbookCalculator";

export type WorkbookEdits = Map<string, Map<string, CellInput>>;

type FormulaValue = ExcelJS.CellFormulaValue | ExcelJS.CellSharedFormulaValue;

function cachedResult(value: CalcValue | undefined) {
	if (value === undefined || value === null) return undefined;
	if (typeof value === "object") {
		return { error: value.error } as ExcelJS.CellErrorValue;
	}
	return value;
}

function cellValue(
	input: CellInput,
	result: CalcValue | undefined,
): ExcelJS.CellValue {
	switch (input.kind) {
		case "empty":
			return null;
		case "formula":
			return { formula: input.formula, result: cachedResult(result) };
		default:
			return input.value;
	}
}

/**
 * Writes cell edits into the workbook and refreshes every formula's cached
 * result, keeping styles, merges and pictures. Excel recalculates on open.
 */
export async function saveWorkbook({
	bytes,
	edits,
	resultAt,
}: {
	bytes: Uint8Array;
	edits: WorkbookEdits;
	resultAt: (sheet: string, address: string) => CalcValue | undefined;
}): Promise<Uint8Array> {
	const workbook = new ExcelJS.Workbook();
	await workbook.xlsx.load(
		normalizeWorkbookPackage(bytes) as unknown as ArrayBuffer,
	);

	// An edit can overwrite the first cell of a shared formula, which the
	// others point to, so every formula is written out in full.
	workbook.eachSheet((sheet) => {
		sheet.eachRow((row) => {
			row.eachCell((cell) => {
				if (cell.type !== ExcelJS.ValueType.Formula || !cell.formula) return;
				const value = cell.value as FormulaValue;
				cell.value = { formula: cell.formula, result: value.result };
			});
		});
	});

	for (const [sheetName, cells] of edits) {
		const sheet = workbook.getWorksheet(sheetName);
		if (!sheet) continue;
		for (const [address, input] of cells) {
			sheet.getCell(address).value = cellValue(
				input,
				resultAt(sheetName, address),
			);
		}
	}

	workbook.eachSheet((sheet) => {
		sheet.eachRow((row) => {
			row.eachCell((cell) => {
				if (cell.type !== ExcelJS.ValueType.Formula || !cell.formula) return;
				const result = cachedResult(resultAt(sheet.name, cell.address));
				if (result === undefined) return;
				cell.value = { formula: cell.formula, result };
			});
		});
	});

	workbook.calcProperties.fullCalcOnLoad = true;
	return new Uint8Array(await workbook.xlsx.writeBuffer());
}
