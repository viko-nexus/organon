import { describe, expect, test } from "bun:test";
import { contextMetrics } from "./contextMetrics";

describe("contextMetrics", () => {
	test("context per step, steps per prompt and the cache-write share of priced cost", () => {
		expect(
			contextMetrics({
				steps: 3700,
				promptSteps: 3676,
				contextTokens: 1_443_000_000,
				cacheWriteUsd: 81,
				estimatedUsd: 405,
				prompts: 86,
			}),
		).toEqual({
			contextPerStep: 390_000,
			stepsPerPrompt: 43,
			cacheWriteShare: 81 / 405,
		});
	});

	test("unknown where there is nothing to divide by", () => {
		expect(
			contextMetrics({
				steps: 0,
				promptSteps: 0,
				contextTokens: 0,
				cacheWriteUsd: 0,
				estimatedUsd: 0,
				prompts: null,
			}),
		).toEqual({
			contextPerStep: null,
			stepsPerPrompt: null,
			cacheWriteShare: null,
		});
		expect(
			contextMetrics({
				steps: 10,
				promptSteps: 0,
				contextTokens: 100,
				cacheWriteUsd: 0,
				estimatedUsd: 1,
				prompts: 4,
			}).stepsPerPrompt,
		).toBeNull();
	});
});
