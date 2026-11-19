import { CFB } from "xlsx";

const DRAWING_NS =
	"http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing";
const DRAWING_PART = /(^|\/)xl\/drawings\/[^/]+\.xml$/;
const DEFAULT_NS_ROOT = new RegExp(`<wsDr\\b[^>]*\\bxmlns="${DRAWING_NS}"`);
// An element name with no prefix, in an opening or closing tag.
const UNPREFIXED_TAG = /<(\/?)([A-Za-z][\w.-]*)(?=[\s/>])/g;

function prefixDrawing(xml: string): string {
	return xml
		.replace(`xmlns="${DRAWING_NS}"`, `xmlns:xdr="${DRAWING_NS}"`)
		.replace(UNPREFIXED_TAG, "<$1xdr:$2");
}

/**
 * ExcelJS reads drawings only when their elements carry the `xdr:` prefix,
 * as Excel writes them. openpyxl writes the same namespace as the default,
 * which leaves ExcelJS with no drawing and a crash on load. This rewrites
 * such drawings with the prefix; other workbooks come back unchanged.
 */
export function normalizeWorkbookPackage(bytes: Uint8Array): Uint8Array {
	const container = CFB.read(bytes, { type: "array" });
	let changed = false;
	container.FullPaths.forEach((path: string, index: number) => {
		if (!DRAWING_PART.test(path)) return;
		const entry = container.FileIndex[index];
		if (!entry?.content) return;
		const xml = new TextDecoder().decode(entry.content as Uint8Array);
		if (!DEFAULT_NS_ROOT.test(xml)) return;
		const content = new TextEncoder().encode(prefixDrawing(xml));
		entry.content = content as unknown as typeof entry.content;
		entry.size = content.length;
		changed = true;
	});
	if (!changed) return bytes;
	return new Uint8Array(
		CFB.write(container, {
			type: "array",
			fileType: "zip",
		}) as ArrayLike<number>,
	);
}
