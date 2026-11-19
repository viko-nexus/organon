import { msg } from "@lingui/core/macro";
import { isOfficeDocumentFile, isSpreadsheetFile } from "shared/file-types";
import type { FileView } from "../../types";
import { BinaryWarningView } from "./BinaryWarningView";

export const binaryWarningView: FileView = {
	id: "binary-warning",
	label: msg({ message: "Binary" }),
	match: (filePath, meta) =>
		meta.isBinary === true &&
		!isOfficeDocumentFile(filePath) &&
		!isSpreadsheetFile(filePath),
	priority: "default",
	documentKind: "bytes",
	Renderer: BinaryWarningView,
};
