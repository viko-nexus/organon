import { describe, expect, it } from "bun:test";
import {
	formatQuotaPercent,
	quotaLeftPercent,
	quotaMeterTone,
} from "./quotaMeterTone";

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

describe("formatQuotaPercent", () => {
	it("rounds a fraction a provider reports", () => {
		expect(formatQuotaPercent(66.70000076293945)).toBe("67%");
		expect(formatQuotaPercent(100)).toBe("100%");
	});
});
