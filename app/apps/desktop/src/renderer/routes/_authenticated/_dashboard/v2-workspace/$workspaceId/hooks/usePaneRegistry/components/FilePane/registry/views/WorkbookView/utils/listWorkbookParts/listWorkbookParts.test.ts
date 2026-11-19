import { describe, expect, it } from "bun:test";
import { testWorkbookBytes } from "../testWorkbook";
import { listWorkbookParts } from "./listWorkbookParts";

describe("listWorkbookParts", () => {
	it("lists the zip parts of a workbook and reads their text", async () => {
		const parts = listWorkbookParts(await testWorkbookBytes());
		expect(parts.paths).toContain("xl/workbook.xml");
		expect(parts.paths.some((path) => path.startsWith("xl/media/"))).toBe(true);
		const drawing = parts.paths.find((path) =>
			/^xl\/drawings\/[^/]+\.xml$/.test(path),
		);
		expect(drawing && parts.readText(drawing)).toContain("xdr:pic");
	});
});
