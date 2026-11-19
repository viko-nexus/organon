import { describe, expect, it } from "bun:test";
import { utils, write } from "xlsx";
import { readWorkbook } from "./readWorkbook";

function xlsxBytes(
	sheets: Record<string, unknown[][]>,
	edit?: (wb: ReturnType<typeof utils.book_new>) => void,
) {
	const wb = utils.book_new();
	for (const [name, rows] of Object.entries(sheets)) {
		utils.book_append_sheet(wb, utils.aoa_to_sheet(rows), name);
	}
	edit?.(wb);
	return new Uint8Array(write(wb, { type: "array", bookType: "xlsx" }));
}

describe("readWorkbook", () => {
	it("reads every sheet in order, with the values Excel shows", () => {
		const bytes = xlsxBytes(
			{
				BoQ: [
					["No", "Keterangan", "Volume"],
					[1, "Pengukuran Bangunan", 42723],
				],
				Notes: [["Pembayaran 40-40-20 persen"]],
			},
			(wb) => {
				const volume = wb.Sheets.BoQ?.C2;
				if (volume) volume.z = "#,##0";
			},
		);

		const sheets = readWorkbook(bytes);

		expect(sheets.map((sheet) => sheet.name)).toEqual(["BoQ", "Notes"]);
		const boq = sheets[0];
		expect(boq?.rows[1]?.cells.map((cell) => cell.text)).toEqual([
			"1",
			"Pengukuran Bangunan",
			"42,723",
		]);
		expect(boq?.rows[1]?.cells[2]).toMatchObject({
			address: "C2",
			numeric: true,
		});
		expect(boq?.rows[1]?.cells[1]?.numeric).toBe(false);
		expect(boq?.rows[1]?.number).toBe(2);
	});

	it("spans merged cells and hides the cells a merge covers", () => {
		const bytes = xlsxBytes(
			{
				S: [
					["Title", null, null],
					["a", "b", "c"],
				],
			},
			(wb) => {
				const sheet = wb.Sheets.S;
				if (sheet)
					sheet["!merges"] = [{ s: { r: 0, c: 0 }, e: { r: 0, c: 2 } }];
			},
		);

		const [sheet] = readWorkbook(bytes);

		expect(sheet?.rows[0]?.cells[0]).toMatchObject({
			text: "Title",
			colSpan: 3,
			rowSpan: 1,
		});
		expect(sheet?.rows[0]?.cells[1]?.covered).toBe(true);
		expect(sheet?.rows[0]?.cells[2]?.covered).toBe(true);
		expect(sheet?.rows[1]?.cells[1]?.covered).toBe(false);
	});

	it("uses the workbook's column widths, with a default for the rest", () => {
		const bytes = xlsxBytes({ S: [["a", "b", "c"]] }, (wb) => {
			const sheet = wb.Sheets.S;
			if (sheet) sheet["!cols"] = [{ wch: 10 }, { wpx: 200 }];
		});

		const [sheet] = readWorkbook(bytes);

		expect(sheet?.columns.map((column) => column.name)).toEqual([
			"A",
			"B",
			"C",
		]);
		expect(sheet?.columns[1]?.width).toBe(200);
		expect(sheet?.columns[0]?.width).toBeGreaterThan(40);
		expect(sheet?.columns[2]?.width).toBe(80);
	});

	it("shows at most the row and column limits and says how big the sheet is", () => {
		const rows = Array.from({ length: 5 }, (_, r) =>
			Array.from({ length: 4 }, (_, c) => `${r}:${c}`),
		);

		const [sheet] = readWorkbook(xlsxBytes({ S: rows }), {
			maxRows: 3,
			maxColumns: 2,
		});

		expect(sheet?.rows).toHaveLength(3);
		expect(sheet?.rows[0]?.cells).toHaveLength(2);
		expect(sheet?.columns).toHaveLength(2);
		expect(sheet?.rowCount).toBe(5);
		expect(sheet?.columnCount).toBe(4);
	});

	it("reads an empty sheet as no rows", () => {
		const [sheet] = readWorkbook(xlsxBytes({ Empty: [] }));
		expect(sheet?.rows).toEqual([]);
		expect(sheet?.rowCount).toBe(0);
	});

	it("reads csv and tsv text", () => {
		const [csv] = readWorkbook("name,total\nBoQ,2640281400\n");
		expect(csv?.rows.map((row) => row.cells.map((cell) => cell.text))).toEqual([
			["name", "total"],
			["BoQ", "2640281400"],
		]);
		const [tsv] = readWorkbook("name\ttotal\nBoQ\t5\n", { delimiter: "\t" });
		expect(tsv?.rows[1]?.cells.map((cell) => cell.text)).toEqual(["BoQ", "5"]);
	});
	it("reads semicolon csv and csv that starts with ID as tables", () => {
		const [semicolon] = readWorkbook("a;b\n1;2\n");
		expect(semicolon?.rows[0]?.cells.map((cell) => cell.text)).toEqual([
			"a",
			"b",
		]);
		const [id] = readWorkbook("ID,Name\n1,Budi\n");
		expect(id?.rows[1]?.cells.map((cell) => cell.text)).toEqual(["1", "Budi"]);
	});
});
