import ExcelJS from "exceljs";
import { CFB } from "xlsx";

const PIXEL_PNG = Buffer.from(
	"iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==",
	"base64",
);

/** A small BoQ-like workbook: styles, a merge, a logo, shared formulas. */
export async function testWorkbookBytes(): Promise<Uint8Array> {
	const workbook = new ExcelJS.Workbook();
	const sheet = workbook.addWorksheet("BoQ");
	sheet.getCell("A1").value = "BoQ Penyusunan Gambar";
	sheet.mergeCells("A1:D1");
	sheet.getCell("A1").font = { bold: true, size: 14 };
	sheet.getRow(2).values = ["No", "Volume", "Harga", "Jumlah"];
	sheet.getCell("A2").fill = {
		type: "pattern",
		pattern: "solid",
		// ExcelJS reads tint but leaves it out of its Color type.
		fgColor: { theme: 0, tint: -0.249977111117893 } as Partial<ExcelJS.Color>,
	};
	sheet.getCell("B3").value = 42723;
	sheet.getCell("C3").value = 6600;
	sheet.getCell("B4").value = 42723;
	sheet.getCell("C4").value = 8600;
	sheet.fillFormula("D3:D4", "B3*C3", [281971800, 367417800]);
	sheet.getCell("D3").numFmt = "#,##0";
	sheet.getCell("D5").value = { formula: "SUM(D3:D4)", result: 649389600 };
	sheet.getCell("D5").border = { top: { style: "thin" } };
	sheet.getColumn(2).width = 20;
	sheet.getRow(2).height = 30;
	const logo = workbook.addImage({
		buffer: PIXEL_PNG as unknown as ArrayBuffer,
		extension: "png",
	});
	sheet.addImage(logo, {
		tl: { col: 5, row: 0 },
		ext: { width: 40, height: 20 },
	});
	workbook.addWorksheet("Notes").getCell("A1").value = "=Pembayaran 40-40-20";
	return new Uint8Array(await workbook.xlsx.writeBuffer());
}

const DRAWING_NS =
	"http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing";

/** Rewrites drawings the way openpyxl writes them: unprefixed, default namespace. */
export async function testOpenpyxlStyleBytes(): Promise<Uint8Array> {
	const container = CFB.read(await testWorkbookBytes(), { type: "array" });
	container.FullPaths.forEach((path: string, index: number) => {
		if (!/xl\/drawings\/[^/]+\.xml$/.test(path)) return;
		const entry = container.FileIndex[index];
		if (!entry?.content) return;
		const xml = new TextDecoder()
			.decode(entry.content as Uint8Array)
			.replace(`xmlns:xdr="${DRAWING_NS}"`, `xmlns="${DRAWING_NS}"`)
			.replaceAll("<xdr:", "<")
			.replaceAll("</xdr:", "</");
		entry.content = new TextEncoder().encode(xml) as never;
		entry.size = (entry.content as Uint8Array).length;
	});
	return CFB.write(container, { type: "array", fileType: "zip" }) as Uint8Array;
}
