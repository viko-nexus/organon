import { describe, expect, it } from "bun:test";
import { mainAreaHoldsWindowChrome } from "./mainAreaHoldsWindowChrome";

describe("mainAreaHoldsWindowChrome", () => {
	it("holds the window controls when the side area is on the right", () => {
		expect(mainAreaHoldsWindowChrome("right", "open")).toBe(true);
		expect(mainAreaHoldsWindowChrome("right", "closed")).toBe(true);
	});

	it("leaves them to an open side area on the left", () => {
		expect(mainAreaHoldsWindowChrome("left", "open")).toBe(false);
		expect(mainAreaHoldsWindowChrome("left", "expanded")).toBe(false);
	});

	it("holds them when the left side area is closed, so the main area is leftmost", () => {
		expect(mainAreaHoldsWindowChrome("left", "closed")).toBe(true);
	});
});
