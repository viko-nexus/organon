interface StepStatsInput {
	steps: number;
	/** Model calls of agents whose typed prompts are counted, sub-agents left out. */
	promptSteps: number;
	/** Model calls of Claude sub-agents, prompted by their parent agent. */
	subagentSteps: number;
	contextTokens: number;
	cacheWriteUsd: number;
	/** Dollars priced from the rate table, the base for the cache-write share. */
	estimatedUsd: number;
	prompts: number | null;
}

/**
 * How heavily work re-reads its context: tokens per model call, model calls
 * per typed prompt (the owner's own sessions), the share of model calls made
 * by sub-agents, and the share of the priced cost spent writing the cache.
 * Null where there is nothing to divide by.
 */
export function contextMetrics(stats: StepStatsInput) {
	return {
		contextPerStep:
			stats.steps > 0 ? Math.round(stats.contextTokens / stats.steps) : null,
		stepsPerPrompt:
			stats.prompts && stats.prompts > 0 && stats.promptSteps > 0
				? Math.round(stats.promptSteps / stats.prompts)
				: null,
		subagentShare:
			stats.steps > 0 && stats.subagentSteps > 0
				? stats.subagentSteps / stats.steps
				: null,
		cacheWriteShare:
			stats.estimatedUsd > 0 ? stats.cacheWriteUsd / stats.estimatedUsd : null,
	};
}
