import type { FileView } from "./types";
import { binaryWarningView } from "./views/BinaryWarningView";
import { codeView } from "./views/CodeView";
import { imageView } from "./views/ImageView";
import { markdownPreviewView } from "./views/MarkdownPreviewView";
import { officePdfView, spreadsheetPdfView } from "./views/OfficePdfView";
import { pdfView } from "./views/PdfView";
import {
	delimitedTextSheetView,
	spreadsheetView,
} from "./views/SpreadsheetView";
import { videoView } from "./views/VideoView";
import { workbookView } from "./views/WorkbookView";

// Order is preserved as a stable tiebreaker for equal-priority views.
// Exclusive views short-circuit resolution when matched.
export const ALL_VIEWS: FileView[] = [
	imageView,
	videoView,
	pdfView,
	workbookView,
	spreadsheetView,
	officePdfView,
	binaryWarningView,
	markdownPreviewView,
	codeView,
	delimitedTextSheetView,
	spreadsheetPdfView,
];
