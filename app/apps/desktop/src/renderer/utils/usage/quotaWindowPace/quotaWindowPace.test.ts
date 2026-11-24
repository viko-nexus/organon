import { describe, expect, it } from "bun:test";
import type { UsageQuotaWindow } from "renderer/hooks/host-service/useHostUsageQuota";
import { quotaTimeLeftPercent, quotaWindowLengthMs } from "./quotaWindowPace";

const HOUR = 60 * 60 * 1000;

function windowOf(id: string, label: string, resetsAt?: string) {
	return { id, label, usedPercent: 0, resetsAt } as unknown as UsageQuotaWindow;
}

describe("quotaWindowLengthMs", () => {
	it("knows Claude's windows and reads the length other labels give", () => {
		expect(quotaWindowLengthMs(windowOf("five_hour", "Session (5h)"))).toBe(
			5 * HOUR,
		);
		expect(quotaWindowLengthMs(windowOf("seven_day", "Weekly"))).toBe(
			168 * HOUR,
		);
		expect(
			quotaWindowLengthMs(windowOf("weekly_scoped:Fable", "Weekly · Fable")),
		).toBe(168 * HOUR);
		expect(quotaWindowLengthMs(windowOf("primary", "30d"))).toBe(720 * HOUR);
		expect(quotaWindowLengthMs(windowOf("other", "Weekly"))).toBe(168 * HOUR);
		expect(quotaWindowLengthMs(windowOf("other", "Credits"))).toBeNull();
		expect(
			quotaWindowLengthMs(windowOf("gemini-5h", "Session — Gemini Models")),
		).toBe(5 * HOUR);
		expect(
			quotaWindowLengthMs(windowOf("3p-5h", "Session — Claude and GPT Models")),
		).toBe(5 * HOUR);
		expect(
			quotaWindowLengthMs(windowOf("extra", "Limit · Opus 4h")),
		).toBeNull();
	});
});

describe("quotaTimeLeftPercent", () => {
	it("is the share of the window still to run", () => {
		const now = Date.parse("2026-11-24T00:00:00.000Z");
		const resets = new Date(now + 2.75 * HOUR).toISOString();
		expect(
			quotaTimeLeftPercent(windowOf("five_hour", "5h", resets), now),
		).toBeCloseTo(55);
		expect(quotaTimeLeftPercent(windowOf("five_hour", "5h"), now)).toBeNull();
		const past = new Date(now - HOUR).toISOString();
		expect(quotaTimeLeftPercent(windowOf("five_hour", "5h", past), now)).toBe(
			0,
		);
	});
});
