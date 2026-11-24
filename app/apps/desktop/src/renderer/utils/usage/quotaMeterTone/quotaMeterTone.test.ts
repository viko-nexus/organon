import { describe, expect, it } from "bun:test";
import { quotaLeftPercent, quotaMeterTone } from "./quotaMeterTone";

describe("quotaLeftPercent", () => {
	it("is what a window has not used, within 0 and 100", () => {
		expect(quotaLeftPercent(0)).toBe(100);
		expect(quotaLeftPercent(69)).toBe(31);
		expect(quotaLeftPercent(100)).toBe(0);
		expect(quotaLeftPercent(130)).toBe(0);
		expect(quotaLeftPercent(-5)).toBe(100);
	});

	it("turns amber under 30% left and red under 10%", () => {
		expect(quotaMeterTone(69)).toBe("normal");
		expect(quotaMeterTone(70)).toBe("warning");
		expect(quotaMeterTone(90)).toBe("danger");
	});
});
