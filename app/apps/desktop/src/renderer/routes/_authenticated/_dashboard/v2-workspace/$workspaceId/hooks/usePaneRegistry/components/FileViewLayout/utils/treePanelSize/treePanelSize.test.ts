import { describe, expect, it } from "bun:test";
import {
	TREE_DEFAULT_WIDTH,
	treeMinSizeForWidth,
	treeSizeForWidth,
	treeWidthForSize,
} from "./treePanelSize";

describe("treeSizeForWidth", () => {
	it("keeps the tree at its pixel width in a wide pane", () => {
		expect(treeSizeForWidth(1200, TREE_DEFAULT_WIDTH)).toBeCloseTo(
			(TREE_DEFAULT_WIDTH / 1200) * 100,
		);
		expect(treeSizeForWidth(2400, TREE_DEFAULT_WIDTH)).toBeCloseTo(
			(TREE_DEFAULT_WIDTH / 2400) * 100,
		);
	});

	it("never lets the tree take more than 60% of the pane", () => {
		expect(treeSizeForWidth(430, TREE_DEFAULT_WIDTH)).toBe(60);
	});

	it("never makes the tree narrower than its minimum width", () => {
		expect(treeSizeForWidth(2000, 100)).toBeCloseTo(9);
	});

	it("falls back to a share of the pane before the pane is measured", () => {
		expect(treeSizeForWidth(null, TREE_DEFAULT_WIDTH)).toBe(35);
		expect(treeSizeForWidth(0, TREE_DEFAULT_WIDTH)).toBe(35);
	});
});

describe("treeMinSizeForWidth", () => {
	it("is the minimum pixel width as a share of the pane, capped at 60%", () => {
		expect(treeMinSizeForWidth(1800)).toBeCloseTo(10);
		expect(treeMinSizeForWidth(250)).toBe(60);
		expect(treeMinSizeForWidth(null)).toBe(20);
	});
});

describe("treeWidthForSize", () => {
	it("turns a share of the pane back into pixels", () => {
		expect(treeWidthForSize(1200, 25)).toBe(300);
	});
});
