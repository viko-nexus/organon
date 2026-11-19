import { describe, expect, test } from "bun:test";
import { sideSlotFlex } from "./sideSlotFlex";

describe("sideSlotFlex", () => {
	test("a right pane spans from its left edge to the window controls", () => {
		expect(sideSlotFlex({ edge: "right", extent: 600 }, 230, "138px")).toBe(
			"0 1 max(0px, calc(600px - 138px))",
		);
	});

	test("a left pane spans from the leading controls to its right edge", () => {
		expect(sideSlotFlex({ edge: "left", extent: 700 }, 230, "138px")).toBe(
			"0 1 470px",
		);
	});

	test("a left pane narrower than the leading controls gets no slot width", () => {
		expect(sideSlotFlex({ edge: "left", extent: 200 }, 230, "138px")).toBe(
			"0 1 0px",
		);
	});
});
