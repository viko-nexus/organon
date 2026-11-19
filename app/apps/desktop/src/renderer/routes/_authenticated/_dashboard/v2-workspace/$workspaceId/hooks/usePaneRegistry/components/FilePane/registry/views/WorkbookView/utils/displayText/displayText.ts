import { SSF } from "xlsx";

export type CellKind =
	| "number"
	| "string"
	| "boolean"
	| "error"
	| "date"
	| "empty";

type Scalar = number | string | boolean | Date | null | undefined;

/** The value a cell shows: a formula's cached result, or the value itself. */
export function shownValue(value: unknown): Scalar | { error: string } {
	if (value === null || value === undefined) return null;
	if (typeof value !== "object" || value instanceof Date)
		return value as Scalar;
	const object = value as Record<string, unknown>;
	if ("error" in object) return { error: String(object.error) };
	if ("formula" in object || "sharedFormula" in object) {
		return shownValue(object.result);
	}
	if (Array.isArray(object.richText)) {
		return (object.richText as { text: string }[])
			.map((run) => run.text)
			.join("");
	}
	if ("text" in object) return shownValue(object.text);
	return null;
}

export function cellKind(value: unknown): CellKind {
	const shown = shownValue(value);
	if (shown === null || shown === undefined || shown === "") return "empty";
	if (shown instanceof Date) return "date";
	if (typeof shown === "object") return "error";
	if (typeof shown === "number") return "number";
	if (typeof shown === "boolean") return "boolean";
	return "string";
}

const EXCEL_EPOCH_DAYS = 25569;

function toSerial(date: Date): number {
	return date.getTime() / 86_400_000 + EXCEL_EPOCH_DAYS;
}

export interface DisplayParts {
	text: string;
	/** Text either side of a format's fill (`*`), which Excel pads apart. */
	fill?: [string, string];
}

const FILL_MARK = "\u0001";

export function displayParts(
	value: unknown,
	numFmt: string | undefined,
): DisplayParts {
	const shown = shownValue(value);
	if (shown === null || shown === undefined) return { text: "" };
	if (typeof shown === "object" && !(shown instanceof Date)) {
		return { text: shown.error };
	}
	if (typeof shown === "boolean") return { text: shown ? "TRUE" : "FALSE" };
	if (typeof shown === "string") return { text: shown };
	const format = numFmt || (shown instanceof Date ? "m/d/yyyy" : "General");
	const number = shown instanceof Date ? toSerial(shown) : shown;
	let formatted: string;
	try {
		formatted = SSF.format(format.replace(/\*./g, `"${FILL_MARK}"`), number);
	} catch {
		return { text: String(number) };
	}
	const [left = "", right] = formatted.split(FILL_MARK);
	if (right === undefined) return { text: formatted.trim() };
	const fill: [string, string] = [left.trim(), right.trim()];
	return { text: fill.filter(Boolean).join(" "), fill };
}

export function displayText(
	value: unknown,
	numFmt: string | undefined,
): string {
	return displayParts(value, numFmt).text;
}
