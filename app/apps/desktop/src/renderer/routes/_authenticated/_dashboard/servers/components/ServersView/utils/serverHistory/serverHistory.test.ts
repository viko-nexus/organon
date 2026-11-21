import { describe, expect, test } from "bun:test";
import { appendHistoryPoint, HISTORY_LIMIT } from "./serverHistory";

describe("appendHistoryPoint", () => {
	test("adds one point per reading and keeps the last ones only", () => {
		let points: ReturnType<typeof appendHistoryPoint> = [];
		for (let i = 0; i < HISTORY_LIMIT + 5; i++) {
			points = appendHistoryPoint(points, {
				at: i,
				cpu: i,
				memory: 50,
				disk: 40,
			});
		}
		expect(points).toHaveLength(HISTORY_LIMIT);
		expect(points[0]?.at).toBe(5);
	});

	test("ignores a reading it already has", () => {
		const once = appendHistoryPoint([], { at: 1, cpu: 1, memory: 1, disk: 1 });
		expect(
			appendHistoryPoint(once, { at: 1, cpu: 9, memory: 9, disk: 9 }),
		).toBe(once);
	});
});
