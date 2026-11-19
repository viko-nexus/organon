import { describe, expect, it } from "bun:test";
import {
	DEFAULT_THEME_PALETTE,
	parseThemePalette,
	resolveColor,
} from "./resolveColor";

describe("resolveColor", () => {
	it("reads an ARGB color", () => {
		expect(resolveColor({ argb: "FF1F4E79" }, DEFAULT_THEME_PALETTE)).toBe(
			"#1F4E79",
		);
	});

	it("maps theme 0 to the light background and 1 to the dark text, as Excel does", () => {
		expect(resolveColor({ theme: 0 }, DEFAULT_THEME_PALETTE)).toBe("#FFFFFF");
		expect(resolveColor({ theme: 1 }, DEFAULT_THEME_PALETTE)).toBe("#000000");
		expect(resolveColor({ theme: 4 }, DEFAULT_THEME_PALETTE)).toBe("#4472C4");
	});

	it("darkens and lightens a theme color by its tint", () => {
		expect(
			resolveColor(
				{ theme: 0, tint: -0.249977111117893 },
				DEFAULT_THEME_PALETTE,
			),
		).toBe("#BFBFBF");
		expect(resolveColor({ theme: 1, tint: 0.5 }, DEFAULT_THEME_PALETTE)).toBe(
			"#808080",
		);
	});

	it("reads the legacy indexed palette, and leaves the system colors to the default", () => {
		expect(resolveColor({ indexed: 10 }, DEFAULT_THEME_PALETTE)).toBe(
			"#FF0000",
		);
		expect(
			resolveColor({ indexed: 64 }, DEFAULT_THEME_PALETTE),
		).toBeUndefined();
		expect(resolveColor(undefined, DEFAULT_THEME_PALETTE)).toBeUndefined();
	});
});

describe("parseThemePalette", () => {
	it("reads the workbook's color scheme in theme order", () => {
		const xml = `<a:theme><a:themeElements><a:clrScheme name="Custom">
			<a:dk1><a:sysClr val="windowText" lastClr="111111"/></a:dk1>
			<a:lt1><a:sysClr val="window" lastClr="FEFEFE"/></a:lt1>
			<a:dk2><a:srgbClr val="222222"/></a:dk2>
			<a:lt2><a:srgbClr val="EEEEEE"/></a:lt2>
			<a:accent1><a:srgbClr val="AA0000"/></a:accent1>
			<a:accent2><a:srgbClr val="00AA00"/></a:accent2>
			<a:accent3><a:srgbClr val="0000AA"/></a:accent3>
			<a:accent4><a:srgbClr val="AAAA00"/></a:accent4>
			<a:accent5><a:srgbClr val="00AAAA"/></a:accent5>
			<a:accent6><a:srgbClr val="AA00AA"/></a:accent6>
			<a:hlink><a:srgbClr val="0563C1"/></a:hlink>
			<a:folHlink><a:srgbClr val="954F72"/></a:folHlink>
		</a:clrScheme></a:themeElements></a:theme>`;
		const palette = parseThemePalette(xml);
		expect(palette.slice(0, 5)).toEqual([
			"#111111",
			"#FEFEFE",
			"#222222",
			"#EEEEEE",
			"#AA0000",
		]);
		expect(resolveColor({ theme: 0 }, palette)).toBe("#FEFEFE");
	});

	it("falls back to the Office palette without a theme", () => {
		expect(parseThemePalette(undefined)).toEqual(DEFAULT_THEME_PALETTE);
	});
});
