import { describe, expect, it } from "bun:test";
import { ringPage, ringsThatFitInRow } from "./ringPage";

describe("ringsThatFitInRow", () => {
	it("shows every group that fits, else as many as fit beside the chevrons", () => {
		expect(ringsThatFitInRow(220, 5)).toBe(5);
		expect(ringsThatFitInRow(220, 7)).toBe(4);
		expect(ringsThatFitInRow(40, 3)).toBe(1);
	});
});

describe("ringPage", () => {
	it("moves one group at a time and stays in range", () => {
		expect(ringPage(7, 5, 0)).toEqual({ start: 0, end: 5 });
		expect(ringPage(7, 5, 1)).toEqual({ start: 1, end: 6 });
		expect(ringPage(7, 5, 9)).toEqual({ start: 2, end: 7 });
		expect(ringPage(7, 5, -1)).toEqual({ start: 0, end: 5 });
	});

	it("shows all groups when they fit, also after some went away", () => {
		expect(ringPage(3, 5, 2)).toEqual({ start: 0, end: 3 });
		expect(ringPage(0, 5, 0)).toEqual({ start: 0, end: 0 });
	});
});
