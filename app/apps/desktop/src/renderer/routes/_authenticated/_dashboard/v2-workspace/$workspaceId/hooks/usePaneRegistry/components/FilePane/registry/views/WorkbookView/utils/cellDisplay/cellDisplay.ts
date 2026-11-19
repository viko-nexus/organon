import type { GridCell } from "../buildSheetGrid";
import { type CellKind, cellKind, displayParts } from "../displayText";
import type { CellInput } from "../parseInput";
import type { CalcValue } from "../WorkbookCalculator";

export interface CellShown {
	text: string;
	fill?: [string, string];
	input: string;
	kind: CellKind;
}

export function inputText(input: CellInput): string {
	switch (input.kind) {
		case "empty":
			return "";
		case "formula":
			return `=${input.formula}`;
		case "boolean":
			return input.value ? "TRUE" : "FALSE";
		case "number":
			return String(input.value);
		case "text":
			return /^[='"]/.test(input.value) ? `'${input.value}` : input.value;
	}
}

function inputValue(input: CellInput): unknown {
	return input.kind === "empty" || input.kind === "formula"
		? null
		: input.value;
}

/**
 * What a cell shows: an unsaved edit, a recalculated formula, or the value
 * saved in the file. `calculated` is set once a cell has been edited.
 */
export function cellDisplay(
	cell: GridCell,
	edit: CellInput | undefined,
	calculated: (() => CalcValue | undefined) | undefined,
): CellShown {
	const isFormula = edit ? edit.kind === "formula" : cell.input.startsWith("=");
	const input = edit ? inputText(edit) : cell.input;
	if (calculated && isFormula) {
		const value = calculated();
		if (value !== undefined) {
			const unknown =
				typeof value === "object" && value !== null && value.unknownFunction;
			if (!(unknown && !edit)) {
				return {
					...displayParts(value, cell.numFmt),
					input,
					kind: cellKind(value),
				};
			}
		}
	}
	if (edit) {
		const value = inputValue(edit);
		return {
			...displayParts(value, cell.numFmt),
			input,
			kind: cellKind(value),
		};
	}
	return {
		text: cell.text,
		fill: cell.fill,
		input: cell.input,
		kind: cell.kind,
	};
}
