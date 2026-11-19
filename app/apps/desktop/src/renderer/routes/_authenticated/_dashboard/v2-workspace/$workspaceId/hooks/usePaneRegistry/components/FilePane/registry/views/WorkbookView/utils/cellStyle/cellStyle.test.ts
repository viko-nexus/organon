import { describe, expect, it } from "bun:test";
import { DEFAULT_THEME_PALETTE } from "../resolveColor";
import { cellStyle } from "./cellStyle";

describe("cellStyle", () => {
	it("turns an Excel header cell into CSS", () => {
		const css = cellStyle(
			{
				font: {
					bold: true,
					size: 12,
					name: "Aptos Narrow",
					color: { theme: 1 },
				},
				fill: {
					type: "pattern",
					pattern: "solid",
					fgColor: { theme: 0, tint: -0.249977111117893 },
				},
				border: {
					left: { style: "thin", color: { argb: "FF000000" } },
					bottom: { style: "medium" },
				},
				alignment: { horizontal: "center", vertical: "middle", wrapText: true },
			},
			DEFAULT_THEME_PALETTE,
			"string",
		);
		expect(css).toMatchObject({
			fontWeight: 700,
			fontSize: "12pt",
			color: "#000000",
			backgroundColor: "#BFBFBF",
			borderLeft: "1px solid #000000",
			borderBottom: "2px solid #000000",
			textAlign: "center",
			verticalAlign: "middle",
			whiteSpace: "pre-wrap",
		});
		expect(String(css.fontFamily)).toStartWith('"Aptos Narrow"');
	});

	it("aligns numbers right and text left when the cell sets no alignment", () => {
		expect(
			cellStyle(undefined, DEFAULT_THEME_PALETTE, "number").textAlign,
		).toBe("right");
		expect(
			cellStyle(undefined, DEFAULT_THEME_PALETTE, "string").textAlign,
		).toBe("left");
		expect(
			cellStyle(undefined, DEFAULT_THEME_PALETTE, "boolean").textAlign,
		).toBe("center");
	});

	it("ignores a pattern fill of none, and indents left text", () => {
		const css = cellStyle(
			{
				fill: { type: "pattern", pattern: "none" },
				alignment: { horizontal: "left", indent: 2 },
			},
			DEFAULT_THEME_PALETTE,
			"string",
		);
		expect(css.backgroundColor).toBeUndefined();
		expect(css.paddingLeft).toBe(20);
	});
});
