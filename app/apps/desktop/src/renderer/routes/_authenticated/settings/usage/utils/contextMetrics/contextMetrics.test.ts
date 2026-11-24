import { describe, expect, test } from "bun:test";
import { contextMetrics } from "./contextMetrics";

describe("contextMetrics", () => {
	test("context per step, steps per prompt and the cache-write share of cost", () => {
		expect(
			contextMetrics(
				{
					steps: 3676,
					contextTokens: 1_433_640_000,
					cacheWriteUsd: 81,
					prompts: 86,
				},
				428,
			),
		).toEqual({
			contextPerStep: 390_000,
			stepsPerPrompt: 43,
			cacheWriteShare: 81 / 428,
		});
	});

	test("unknown where there is nothing to divide by", () => {
		expect(
			contextMetrics(
				{ steps: 0, contextTokens: 0, cacheWriteUsd: 0, prompts: null },
				0,
			),
		).toEqual({
			contextPerStep: null,
			stepsPerPrompt: null,
			cacheWriteShare: null,
		});
		expect(
			contextMetrics(
				{ steps: 10, contextTokens: 100, cacheWriteUsd: 0, prompts: 0 },
				1,
			).stepsPerPrompt,
		).toBeNull();
	});
});
