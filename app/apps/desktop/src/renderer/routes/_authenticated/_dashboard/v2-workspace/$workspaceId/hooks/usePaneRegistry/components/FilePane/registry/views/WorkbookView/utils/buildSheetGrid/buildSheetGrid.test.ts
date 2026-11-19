import { describe, expect, it } from "bun:test";
import ExcelJS from "exceljs";
import { DEFAULT_THEME_PALETTE } from "../resolveColor";
import { testWorkbookBytes } from "../testWorkbook";
import { buildSheetGrid } from "./buildSheetGrid";

async function grid(
	options: {
		minRows?: number;
		minColumns?: number;
		extraRows?: number;
		extraColumns?: number;
	} = {},
) {
	const workbook = new ExcelJS.Workbook();
	await workbook.xlsx.load(
		(await testWorkbookBytes()) as unknown as ArrayBuffer,
	);
	const sheet = workbook.getWorksheet("BoQ");
	if (!sheet) throw new Error("missing sheet");
	return buildSheetGrid(sheet, workbook, DEFAULT_THEME_PALETTE, options);
}

describe("buildSheetGrid", () => {
	it("shows values as Excel formats them, and formulas as the editor sees them", async () => {
		const sheet = await grid();
		const d3 = sheet.rows[2]?.cells[3];
		expect(d3).toMatchObject({
			address: "D3",
			text: "281,971,800",
			input: "=B3*C3",
			kind: "number",
		});
		expect(sheet.rows[3]?.cells[3]?.input).toBe("=B4*C4");
		expect(sheet.rows[2]?.cells[1]?.input).toBe("42723");
	});

	it("spans merges and carries cell styles", async () => {
		const sheet = await grid();
		const a1 = sheet.rows[0]?.cells[0];
		expect(a1).toMatchObject({ colSpan: 4, rowSpan: 1, covered: false });
		expect(a1?.style.fontWeight).toBe(700);
		expect(sheet.rows[0]?.cells[1]?.covered).toBe(true);
		expect(sheet.rows[1]?.cells[0]?.style.backgroundColor).toBe("#BFBFBF");
		expect(sheet.rows[4]?.cells[3]?.style.borderTop).toBe("1px solid #000000");
	});

	it("sizes columns and rows like Excel, with room to type past the data", async () => {
		const sheet = await grid({
			minRows: 10,
			minColumns: 8,
			extraRows: 0,
			extraColumns: 0,
		});
		expect(sheet.columns[1]?.width).toBe(145);
		expect(sheet.columns[0]?.width).toBe(64);
		expect(sheet.rows[1]?.height).toBe(40);
		expect(sheet.rows[0]?.height).toBe(20);
		expect(sheet.rows).toHaveLength(10);
		expect(sheet.columns).toHaveLength(8);
		expect(sheet.columns[7]?.name).toBe("H");
	});

	it("places images by their anchor", async () => {
		const sheet = await grid();
		expect(sheet.images).toHaveLength(1);
		const [image] = sheet.images;
		const leftOfF = sheet.columns
			.slice(0, 5)
			.reduce((total, column) => total + column.width, 0);
		expect(image).toMatchObject({
			extension: "png",
			left: leftOfF,
			top: 0,
			width: 40,
			height: 20,
		});
		expect(image?.data.length).toBeGreaterThan(0);
	});
});
