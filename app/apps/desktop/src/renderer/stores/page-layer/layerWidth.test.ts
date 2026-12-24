import { describe, expect, it } from "bun:test";
import { LAYER_MIN_WIDTH, layerWidth } from "./layerWidth";

describe("layerWidth", () => {
	it("defaults to all of the space, up to the chat pane", () => {
		expect(layerWidth(undefined, 1000)).toEqual({
			width: 1000,
			min: LAYER_MIN_WIDTH,
			max: 1000,
		});
	});

	it("keeps a saved width inside the minimum and the chat pane", () => {
		expect(layerWidth(700, 1000).width).toBe(700);
		expect(layerWidth(1400, 1000).width).toBe(1000);
		expect(layerWidth(100, 1000).width).toBe(LAYER_MIN_WIDTH);
	});

	it("takes a page's own minimum", () => {
		expect(layerWidth(500, 1000, 800)).toEqual({
			width: 800,
			min: 800,
			max: 1000,
		});
		expect(layerWidth(500, 700, 800).width).toBe(700);
	});

	it("fills a space narrower than the minimum", () => {
		expect(layerWidth(700, 300)).toEqual({ width: 300, min: 300, max: 300 });
		expect(layerWidth(undefined, -5)).toEqual({ width: 0, min: 0, max: 0 });
	});
});
