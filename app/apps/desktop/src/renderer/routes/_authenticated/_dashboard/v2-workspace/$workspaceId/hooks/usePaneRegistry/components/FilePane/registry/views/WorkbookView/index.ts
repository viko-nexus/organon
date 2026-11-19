import { msg } from "@lingui/core/macro";
import { isExcelWorkbookFile } from "shared/file-types";
import type { FileView } from "../../types";
import { WorkbookView } from "./WorkbookView";

export const workbookView: FileView = {
	id: "workbook",
	label: msg({ message: "Sheet" }),
	match: (filePath) => isExcelWorkbookFile(filePath),
	priority: "default",
	documentKind: "bytes",
	Renderer: WorkbookView,
};
