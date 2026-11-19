/** Workbook parts ExcelJS cannot write back, so a save could lose them. */
export type EditBlocker =
	| "macros"
	| "charts"
	| "pivot-tables"
	| "external-links"
	| "slicers"
	| "shapes"
	| "tables"
	| "threaded-comments";

const PART_PREFIXES: [string, EditBlocker][] = [
	["xl/vbaProject.bin", "macros"],
	["xl/charts/", "charts"],
	["xl/chartsheets/", "charts"],
	["xl/pivotTables/", "pivot-tables"],
	["xl/pivotCache/", "pivot-tables"],
	["xl/externalLinks/", "external-links"],
	["xl/slicers/", "slicers"],
	["xl/slicerCaches/", "slicers"],
	["xl/timelines/", "slicers"],
	["xl/timelineCaches/", "slicers"],
	["xl/ctrlProps/", "shapes"],
	["xl/activeX/", "shapes"],
	["xl/tables/", "tables"],
	["xl/threadedComments/", "threaded-comments"],
];

// A drawing may hold pictures, which survive a save, or shapes and charts.
const NON_PICTURE_DRAWING = /<xdr:(sp|cxnSp|graphicFrame|grpSp)[\s>]/;

export function findEditBlockers(
	paths: string[],
	readText: (path: string) => string,
): EditBlocker[] {
	const found = new Set<EditBlocker>();
	for (const path of paths) {
		const normalized = path.replace(/^\/+/, "");
		for (const [prefix, blocker] of PART_PREFIXES) {
			if (normalized.startsWith(prefix)) found.add(blocker);
		}
		if (
			/^xl\/drawings\/[^/]+\.xml$/.test(normalized) &&
			NON_PICTURE_DRAWING.test(readText(path))
		) {
			found.add("shapes");
		}
	}
	return [...found];
}
