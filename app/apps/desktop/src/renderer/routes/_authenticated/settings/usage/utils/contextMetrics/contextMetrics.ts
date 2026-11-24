interface StepStatsInput {
	steps: number;
	contextTokens: number;
	cacheWriteUsd: number;
	prompts: number | null;
}

/**
 * How heavily work re-reads its context: tokens per model call, model calls
 * per typed prompt, and the share of the cost spent writing the cache.
 * Null where there is nothing to divide by.
 */
export function contextMetrics(stats: StepStatsInput, usd: number) {
	return {
		contextPerStep:
			stats.steps > 0 ? Math.round(stats.contextTokens / stats.steps) : null,
		stepsPerPrompt:
			stats.prompts && stats.prompts > 0
				? Math.round(stats.steps / stats.prompts)
				: null,
		cacheWriteShare: usd > 0 ? stats.cacheWriteUsd / usd : null,
	};
}
