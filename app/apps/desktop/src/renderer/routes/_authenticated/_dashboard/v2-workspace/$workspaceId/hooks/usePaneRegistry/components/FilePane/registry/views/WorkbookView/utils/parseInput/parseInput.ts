export type CellInput =
	| { kind: "empty" }
	| { kind: "formula"; formula: string }
	| { kind: "number"; value: number }
	| { kind: "boolean"; value: boolean }
	| { kind: "text"; value: string };

const PLAIN_NUMBER = /^-?(\d+\.?\d*|\.\d+)(e[+-]?\d+)?$/i;
const GROUPED_NUMBER = /^-?\d{1,3}(,\d{3})+(\.\d+)?$/;

/** Reads what the user typed into a cell the way Excel does. */
export function parseInput(text: string): CellInput {
	const trimmed = text.trim();
	if (trimmed === "") return { kind: "empty" };
	// A leading apostrophe keeps the rest as text, as in Excel.
	if (text.startsWith("'")) return { kind: "text", value: text.slice(1) };
	if (trimmed.startsWith("=") && trimmed.length > 1) {
		return { kind: "formula", formula: trimmed.slice(1) };
	}
	if (PLAIN_NUMBER.test(trimmed)) {
		return { kind: "number", value: Number(trimmed) };
	}
	if (GROUPED_NUMBER.test(trimmed)) {
		return { kind: "number", value: Number(trimmed.replaceAll(",", "")) };
	}
	if (trimmed.endsWith("%") && PLAIN_NUMBER.test(trimmed.slice(0, -1))) {
		return { kind: "number", value: Number(trimmed.slice(0, -1)) / 100 };
	}
	const upper = trimmed.toUpperCase();
	if (upper === "TRUE" || upper === "FALSE") {
		return { kind: "boolean", value: upper === "TRUE" };
	}
	return { kind: "text", value: text };
}
