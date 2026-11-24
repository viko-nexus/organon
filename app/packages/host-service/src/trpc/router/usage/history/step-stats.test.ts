import { describe, expect, test } from "bun:test";
import { cacheWriteUsd } from "./pricing";
import { addStep, emptyStepStats } from "./step-stats";

describe("step stats", () => {
	test("each model call adds its whole context: uncached, cache read and written", () => {
		const stats = emptyStepStats();
		addStep(
			stats,
			{
				uncachedInput: 10,
				cachedInput: 490_000,
				cacheWrite5m: 2_000,
				cacheWrite1h: 0,
			},
			0.5,
		);
		addStep(
			stats,
			{
				uncachedInput: 0,
				cachedInput: 500_000,
				cacheWrite5m: 0,
				cacheWrite1h: 1_000,
			},
			0.25,
		);
		expect(stats).toEqual({
			steps: 2,
			contextTokens: 993_010,
			cacheWriteUsd: 0.75,
		});
	});

	test("cache writes cost 1.25x input for 5 minutes and 2x for an hour", () => {
		const rate = { inputPerM: 4, outputPerM: 20 };
		expect(
			cacheWriteUsd(rate, { cacheWrite5m: 1_000_000, cacheWrite1h: 1_000_000 }),
		).toBeCloseTo(4 * 1.25 + 4 * 2);
	});
});
