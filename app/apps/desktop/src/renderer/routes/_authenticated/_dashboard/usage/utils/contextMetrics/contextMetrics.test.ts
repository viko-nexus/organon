import { describe, expect, test } from "bun:test";
import { contextMetrics } from "./contextMetrics";

describe("contextMetrics", () => {
	test("context per step, steps per prompt and the cache-write share of priced cost", () => {
		expect(
			contextMetrics({
				steps: 3700,
				promptSteps: 3676,
				subagentSteps: 0,
				contextTokens: 1_443_000_000,
				cacheWriteUsd: 81,
				estimatedUsd: 405,
				prompts: 86,
			}),
		).toEqual({
			contextPerStep: 390_000,
			stepsPerPrompt: 43,
			subagentShare: null,
			cacheWriteShare: 81 / 405,
		});
	});

	test("unknown where there is nothing to divide by", () => {
		expect(
			contextMetrics({
				steps: 0,
				promptSteps: 0,
				subagentSteps: 0,
				contextTokens: 0,
				cacheWriteUsd: 0,
				estimatedUsd: 0,
				prompts: null,
			}),
		).toEqual({
			contextPerStep: null,
			stepsPerPrompt: null,
			subagentShare: null,
			cacheWriteShare: null,
		});
		expect(
			contextMetrics({
				steps: 10,
				promptSteps: 0,
				subagentSteps: 0,
				contextTokens: 100,
				cacheWriteUsd: 0,
				estimatedUsd: 1,
				prompts: 4,
			}).stepsPerPrompt,
		).toBeNull();
	});

	test("sub-agent steps are a share of all steps, outside steps per prompt", () => {
		// organon in the phase 09 re-measure of 2026-12-29: 15,473 of 17,408 steps by sub-agents.
		const metrics = contextMetrics({
			steps: 17_408,
			promptSteps: 1_935,
			subagentSteps: 15_473,
			contextTokens: 17_408 * 100_000,
			cacheWriteUsd: 0,
			estimatedUsd: 0,
			prompts: 80,
		});
		expect(metrics.stepsPerPrompt).toBe(24);
		expect(metrics.subagentShare).toBeCloseTo(15_473 / 17_408);
		expect(metrics.contextPerStep).toBe(100_000);
	});
});
