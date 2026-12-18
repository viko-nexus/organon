import { describe, expect, it } from "bun:test";
import { flattenBitmapOntoWhite } from "./flatten-capture";

describe("flattenBitmapOntoWhite", () => {
	it("paints transparent and see-through pixels on white, as a tab shows them", () => {
		// Premultiplied pixels from a real webview capture: no page background, a
		// half-black modal backdrop, and an opaque purple button.
		const bitmap = Uint8Array.from([
			0, 0, 0, 0, 0, 0, 0, 128, 149, 76, 104, 255,
		]);

		expect(flattenBitmapOntoWhite(bitmap)).toBe(true);
		expect([...bitmap]).toEqual([
			255, 255, 255, 255, 127, 127, 127, 255, 149, 76, 104, 255,
		]);
	});

	it("leaves an opaque capture alone", () => {
		const bitmap = Uint8Array.from([10, 20, 30, 255]);

		expect(flattenBitmapOntoWhite(bitmap)).toBe(false);
		expect([...bitmap]).toEqual([10, 20, 30, 255]);
	});
});
