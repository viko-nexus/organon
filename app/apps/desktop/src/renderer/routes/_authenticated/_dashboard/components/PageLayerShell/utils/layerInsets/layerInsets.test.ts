import { describe, expect, it } from "bun:test";
import { layerInsets } from "./layerInsets";

const box = (left: number, width: number) => ({
	left,
	right: left + width,
	width,
});

describe("layerInsets", () => {
	it("stops at the chat pane on the right", () => {
		expect(layerInsets(box(200, 1000), box(200, 600))).toEqual({
			left: 0,
			right: 400,
		});
	});

	it("starts after the chat pane on the left", () => {
		expect(layerInsets(box(200, 1000), box(600, 600))).toEqual({
			left: 400,
			right: 0,
		});
	});

	it("covers the whole area without a center area to follow", () => {
		expect(layerInsets(box(200, 1000), null)).toEqual({ left: 0, right: 0 });
		expect(layerInsets(box(200, 1000), box(1200, 0))).toEqual({
			left: 0,
			right: 0,
		});
	});

	it("never goes negative when the center area overflows", () => {
		expect(layerInsets(box(200, 1000), box(150, 1100.4))).toEqual({
			left: 0,
			right: 0,
		});
	});
});
