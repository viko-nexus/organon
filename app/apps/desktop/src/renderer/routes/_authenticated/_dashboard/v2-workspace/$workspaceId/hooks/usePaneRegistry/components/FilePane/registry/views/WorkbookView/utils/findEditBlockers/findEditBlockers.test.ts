import { describe, expect, it } from "bun:test";
import { findEditBlockers } from "./findEditBlockers";

const PICTURE_DRAWING =
	"<xdr:wsDr><xdr:twoCellAnchor><xdr:pic><xdr:nvPicPr/></xdr:pic></xdr:twoCellAnchor></xdr:wsDr>";

describe("findEditBlockers", () => {
	it("allows a plain workbook with a picture", () => {
		const parts: Record<string, string> = {
			"xl/workbook.xml": "",
			"xl/worksheets/sheet1.xml": "",
			"xl/drawings/drawing1.xml": PICTURE_DRAWING,
			"xl/media/image1.png": "",
			"xl/comments1.xml": "",
		};
		expect(
			findEditBlockers(Object.keys(parts), (path) => parts[path] ?? ""),
		).toEqual([]);
	});

	it("names each part a save could lose", () => {
		const parts: Record<string, string> = {
			"xl/vbaProject.bin": "",
			"xl/charts/chart1.xml": "",
			"xl/pivotTables/pivotTable1.xml": "",
			"xl/externalLinks/externalLink1.xml": "",
			"xl/tables/table1.xml": "",
			"xl/drawings/drawing1.xml":
				"<xdr:wsDr><xdr:twoCellAnchor><xdr:sp><xdr:nvSpPr/></xdr:sp></xdr:twoCellAnchor></xdr:wsDr>",
		};
		expect(
			findEditBlockers(Object.keys(parts), (path) => parts[path] ?? "").sort(),
		).toEqual([
			"charts",
			"external-links",
			"macros",
			"pivot-tables",
			"shapes",
			"tables",
		]);
	});
});
