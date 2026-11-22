import { describe, expect, test } from "bun:test";
import { createReturnTracker } from "./return-tracker";

describe("createReturnTracker", () => {
	test("counts a focus as a return only after the app was away a minute", () => {
		const tracker = createReturnTracker(60_000);
		expect(tracker.focus(0)).toBe(false);
		tracker.blur(1_000);
		expect(tracker.focus(30_000)).toBe(false);
		tracker.blur(40_000);
		expect(tracker.focus(100_000)).toBe(true);
		expect(tracker.focus(200_000)).toBe(false);
	});
});
