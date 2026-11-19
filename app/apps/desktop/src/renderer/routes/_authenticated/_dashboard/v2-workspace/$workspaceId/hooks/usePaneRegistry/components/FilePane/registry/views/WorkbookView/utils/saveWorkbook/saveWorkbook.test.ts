import { describe, expect, it } from "bun:test";
import ExcelJS from "exceljs";
import { listWorkbookParts } from "../listWorkbookParts";
import { testOpenpyxlStyleBytes, testWorkbookBytes } from "../testWorkbook";
import { saveWorkbook } from "./saveWorkbook";

describe("saveWorkbook", () => {
	it("writes the edits and keeps styles, merges, the logo and formulas", async () => {
		const bytes = await saveWorkbook({
			bytes: await testWorkbookBytes(),
			edits: new Map([
				[
					"BoQ",
					new Map([
						["C3", { kind: "number" as const, value: 7000 }],
						["A6", { kind: "text" as const, value: "Catatan" }],
						["D4", { kind: "formula" as const, formula: "B4*C4*2" }],
					]),
				],
			]),
			resultAt: (sheet, address) =>
				sheet === "BoQ"
					? (
							{ D3: 299061000, D4: 734835600, D5: 1033896600 } as Record<
								string,
								number
							>
						)[address]
					: undefined,
		});

		const workbook = new ExcelJS.Workbook();
		await workbook.xlsx.load(bytes as unknown as ArrayBuffer);
		const sheet = workbook.getWorksheet("BoQ");
		expect(sheet?.getCell("C3").value).toBe(7000);
		expect(sheet?.getCell("A6").value).toBe("Catatan");
		expect(sheet?.getCell("D4").formula).toBe("B4*C4*2");
		expect(sheet?.getCell("D3").formula).toBe("B3*C3");
		expect(sheet?.getCell("D3").result).toBe(299061000);
		expect(sheet?.getCell("D5").result).toBe(1033896600);
		expect(sheet?.getCell("A1").font?.bold).toBe(true);
		expect(sheet?.getCell("D3").numFmt).toBe("#,##0");
		expect(sheet?.model.merges).toContain("A1:D1");
		expect(sheet?.getImages()).toHaveLength(1);
		// ExcelJS writes calcPr but does not read it back.
		expect(listWorkbookParts(bytes).readText("xl/workbook.xml")).toContain(
			'fullCalcOnLoad="1"',
		);
		expect(workbook.getWorksheet("Notes")?.getCell("A1").value).toBe(
			"=Pembayaran 40-40-20",
		);
	});

	it("keeps the rest of a shared formula when its first cell is overwritten", async () => {
		const bytes = await saveWorkbook({
			bytes: await testWorkbookBytes(),
			edits: new Map([
				["BoQ", new Map([["D3", { kind: "number" as const, value: 1 }]])],
			]),
			resultAt: () => undefined,
		});
		const workbook = new ExcelJS.Workbook();
		await workbook.xlsx.load(bytes as unknown as ArrayBuffer);
		expect(workbook.getWorksheet("BoQ")?.getCell("D3").value).toBe(1);
		expect(workbook.getWorksheet("BoQ")?.getCell("D4").formula).toBe("B4*C4");
	});

	it("saves a workbook openpyxl wrote, keeping its picture", async () => {
		const bytes = await saveWorkbook({
			bytes: await testOpenpyxlStyleBytes(),
			edits: new Map([
				["BoQ", new Map([["C3", { kind: "number" as const, value: 7000 }]])],
			]),
			resultAt: () => undefined,
		});
		const workbook = new ExcelJS.Workbook();
		await workbook.xlsx.load(bytes as unknown as ArrayBuffer);
		expect(workbook.getWorksheet("BoQ")?.getCell("C3").value).toBe(7000);
		expect(workbook.getWorksheet("BoQ")?.getImages()).toHaveLength(1);
	});

	it("clears a cell an edit emptied", async () => {
		const bytes = await saveWorkbook({
			bytes: await testWorkbookBytes(),
			edits: new Map([["BoQ", new Map([["B3", { kind: "empty" as const }]])]]),
			resultAt: () => undefined,
		});
		const workbook = new ExcelJS.Workbook();
		await workbook.xlsx.load(bytes as unknown as ArrayBuffer);
		expect(workbook.getWorksheet("BoQ")?.getCell("B3").value).toBeNull();
	});
});
