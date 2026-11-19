import { msg } from "@lingui/core/macro";
import { isDelimitedTextFile, isSpreadsheetFile } from "shared/file-types";
import type { FileView } from "../../types";
import { SpreadsheetView } from "./SpreadsheetView";

export const spreadsheetView: FileView = {
	id: "spreadsheet",
	label: msg({ message: "Sheet" }),
	match: (filePath) => isSpreadsheetFile(filePath),
	priority: "default",
	documentKind: "bytes",
	Renderer: SpreadsheetView,
};

/** csv and tsv stay text by default; the sheet is a second view. */
export const delimitedTextSheetView: FileView = {
	id: "spreadsheet-text",
	label: msg({ message: "Sheet" }),
	match: (filePath, meta) =>
		isDelimitedTextFile(filePath) && meta.isBinary !== true,
	priority: "option",
	documentKind: "text",
	Renderer: SpreadsheetView,
};
