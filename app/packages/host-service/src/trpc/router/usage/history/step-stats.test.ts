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
			{
				cacheWriteUsd: 0.5,
				estimatedUsd: 2,
				countsPrompts: true,
				subagent: false,
			},
		);
		addStep(
			stats,
			{
				uncachedInput: 0,
				cachedInput: 500_000,
				cacheWrite5m: 0,
				cacheWrite1h: 1_000,
			},
			{
				cacheWriteUsd: 0.25,
				estimatedUsd: 1,
				countsPrompts: true,
				subagent: false,
			},
		);
		expect(stats).toEqual({
			steps: 2,
			promptSteps: 2,
			subagentSteps: 0,
			contextTokens: 993_010,
			cacheWriteUsd: 0.75,
			estimatedUsd: 3,
		});
	});

	test("steps of agents whose prompts are not counted stay out of steps per prompt", () => {
		const stats = emptyStepStats();
		const entry = {
			uncachedInput: 1,
			cachedInput: 1,
			cacheWrite5m: 0,
			cacheWrite1h: 0,
		};
		addStep(stats, entry, {
			cacheWriteUsd: 0,
			estimatedUsd: 0,
			countsPrompts: false,
			subagent: false,
		});
		expect([stats.steps, stats.promptSteps]).toEqual([1, 0]);
	});

	test("sub-agent steps count apart, never toward steps per prompt", () => {
		const stats = emptyStepStats();
		const entry = {
			uncachedInput: 1,
			cachedInput: 1,
			cacheWrite5m: 0,
			cacheWrite1h: 0,
		};
		const cost = { cacheWriteUsd: 0, estimatedUsd: 0, countsPrompts: true };
		addStep(stats, entry, { ...cost, subagent: true });
		addStep(stats, entry, { ...cost, subagent: false });
		expect([stats.steps, stats.promptSteps, stats.subagentSteps]).toEqual([
			2, 1, 1,
		]);
	});

	test("cache writes cost 1.25x input for 5 minutes and 2x for an hour", () => {
		const rate = { inputPerM: 4, outputPerM: 20 };
		expect(
			cacheWriteUsd(rate, { cacheWrite5m: 1_000_000, cacheWrite1h: 1_000_000 }),
		).toBeCloseTo(4 * 1.25 + 4 * 2);
	});
});
