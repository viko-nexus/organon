import { msg } from "@lingui/core/macro";
import { isOfficeDocumentFile, isSpreadsheetFile } from "shared/file-types";
import type { FileView } from "../../types";
import { OfficePdfView } from "./OfficePdfView";

export const officePdfView: FileView = {
	id: "office-pdf",
	label: msg({ message: "Preview" }),
	match: (filePath) => isOfficeDocumentFile(filePath),
	priority: "default",
	documentKind: "custom",
	Renderer: OfficePdfView,
};

/** A spreadsheet's print layout, next to its sheet view. */
export const spreadsheetPdfView: FileView = {
	id: "spreadsheet-pdf",
	label: msg({ message: "PDF" }),
	match: (filePath) => isSpreadsheetFile(filePath),
	priority: "option",
	documentKind: "custom",
	Renderer: OfficePdfView,
};
