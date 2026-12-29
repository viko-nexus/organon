import type { UsageLogEntry } from "./parse";

/** How heavily a session or workspace re-reads its context, per model call. */
export interface StepStats {
	/** Model calls. */
	steps: number;
	/** Model calls of agents whose typed prompts are counted (Claude), sub-agents left out. */
	promptSteps: number;
	/** Model calls of Claude sub-agents: no typed prompts of their own. */
	subagentSteps: number;
	/** Tokens sent as context across those calls: uncached, cache read and written. */
	contextTokens: number;
	/** Estimated dollars spent writing the context to the cache. */
	cacheWriteUsd: number;
	/** Dollars priced from the rate table, the base for the cache-write share. */
	estimatedUsd: number;
}

export function emptyStepStats(): StepStats {
	return {
		steps: 0,
		promptSteps: 0,
		subagentSteps: 0,
		contextTokens: 0,
		cacheWriteUsd: 0,
		estimatedUsd: 0,
	};
}

export function addStep(
	stats: StepStats,
	entry: Pick<
		UsageLogEntry,
		"uncachedInput" | "cachedInput" | "cacheWrite5m" | "cacheWrite1h"
	>,
	cost: {
		cacheWriteUsd: number;
		estimatedUsd: number;
		countsPrompts: boolean;
		subagent: boolean;
	},
): void {
	stats.steps += 1;
	if (cost.subagent) stats.subagentSteps += 1;
	else if (cost.countsPrompts) stats.promptSteps += 1;
	stats.contextTokens +=
		entry.uncachedInput +
		entry.cachedInput +
		entry.cacheWrite5m +
		entry.cacheWrite1h;
	stats.cacheWriteUsd += cost.cacheWriteUsd;
	stats.estimatedUsd += cost.estimatedUsd;
}
