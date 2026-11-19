import { describe, expect, it } from "bun:test";
import ExcelJS from "exceljs";
import { testOpenpyxlStyleBytes, testWorkbookBytes } from "../testWorkbook";
import { normalizeWorkbookPackage } from "./normalizeWorkbookPackage";

async function load(bytes: Uint8Array) {
	const workbook = new ExcelJS.Workbook();
	await workbook.xlsx.load(bytes as unknown as ArrayBuffer);
	return workbook;
}

describe("normalizeWorkbookPackage", () => {
	it("lets ExcelJS read drawings written without the xdr prefix, as openpyxl writes them", async () => {
		const openpyxl = await testOpenpyxlStyleBytes();
		await expect(load(openpyxl)).rejects.toThrow();

		const workbook = await load(normalizeWorkbookPackage(openpyxl));

		expect(workbook.getWorksheet("BoQ")?.getImages()).toHaveLength(1);
		expect(workbook.getWorksheet("BoQ")?.getCell("A1").value).toBe(
			"BoQ Penyusunan Gambar",
		);
	});

	it("returns a workbook that needs no change as it is", async () => {
		const bytes = await testWorkbookBytes();
		expect(normalizeWorkbookPackage(bytes)).toBe(bytes);
	});
});
