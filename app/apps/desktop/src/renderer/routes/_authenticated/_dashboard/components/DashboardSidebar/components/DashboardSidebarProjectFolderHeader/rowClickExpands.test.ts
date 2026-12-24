import { describe, expect, test } from "bun:test";
import { rowClickExpands } from "./rowClickExpands";

describe("rowClickExpands", () => {
	test("selecting a collapsed folder opens it", () => {
		expect(rowClickExpands({ isSelected: false, isCollapsed: true })).toBe(
			true,
		);
	});

	test("selecting an expanded folder leaves it open", () => {
		expect(rowClickExpands({ isSelected: false, isCollapsed: false })).toBe(
			false,
		);
	});

	test("deselecting leaves the folder as it is", () => {
		expect(rowClickExpands({ isSelected: true, isCollapsed: false })).toBe(
			false,
		);
		expect(rowClickExpands({ isSelected: true, isCollapsed: true })).toBe(
			false,
		);
	});
});
