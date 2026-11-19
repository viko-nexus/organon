import { describe, expect, it } from "bun:test";
import { pickDefaultView, resolveViews } from "./resolveViews";

const ids = (filePath: string, isBinary?: boolean) =>
	resolveViews(filePath, { isBinary }).map((view) => view.id);

describe("resolveViews for office documents", () => {
	it("opens a workbook as a sheet, with its PDF layout as an option", () => {
		expect(ids("/repo/docs/BoQ R0.xlsx", true)).toEqual([
			"workbook",
			"spreadsheet-pdf",
		]);
		expect(ids("/repo/macro.xlsm", true)).toEqual([
			"workbook",
			"spreadsheet-pdf",
		]);
		expect(ids("/repo/old.xls", true)).toEqual([
			"spreadsheet",
			"spreadsheet-pdf",
		]);
	});

	it("opens word and slide files as a converted preview, without the binary warning", () => {
		expect(ids("/repo/proposal.docx", true)).toEqual(["office-pdf"]);
		expect(ids("/repo/deck.pptx", true)).toEqual(["office-pdf"]);
	});

	it("keeps an rtf file editable as text, with the preview first", () => {
		expect(ids("/repo/letter.rtf", false)).toEqual(["office-pdf", "code"]);
	});

	it("keeps csv as code, with a sheet view to switch to", () => {
		const views = resolveViews("/repo/data.csv", { isBinary: false });
		expect(views.map((view) => view.id)).toEqual(["code", "spreadsheet-text"]);
		expect(pickDefaultView(views)?.id).toBe("code");
	});

	it("still warns about other binary files", () => {
		expect(ids("/repo/archive.zip", true)).toEqual(["binary-warning"]);
	});
});
