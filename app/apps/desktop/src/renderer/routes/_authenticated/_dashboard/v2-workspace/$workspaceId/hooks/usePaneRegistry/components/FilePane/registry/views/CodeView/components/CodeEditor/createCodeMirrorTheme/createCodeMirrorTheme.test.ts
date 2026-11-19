import { describe, expect, it } from "bun:test";
import {
	builtInThemes,
	DEFAULT_THEME_ID,
	getBuiltInTheme,
	getEditorTheme,
} from "shared/themes";
import { editorHighlightColors } from "./createCodeMirrorTheme";

describe("editorHighlightColors", () => {
	it("paints selections with each theme's selection color", () => {
		for (const theme of builtInThemes) {
			expect(editorHighlightColors(theme).selection).toBe(
				getEditorTheme(theme).colors.selection,
			);
		}
	});

	it("gives the default dark theme a selection that stands out from the background", () => {
		const theme = getBuiltInTheme(DEFAULT_THEME_ID);
		if (!theme) throw new Error("missing default theme");
		// The accent at half opacity was nearly the background color.
		expect(editorHighlightColors(theme).selection).toBe(
			"rgba(224, 120, 80, 0.25)",
		);
	});
});
