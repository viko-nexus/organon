import type { UsageLogEntry } from "./parse";

/** How heavily a session or workspace re-reads its context, per model call. */
export interface StepStats {
	/** Model calls. */
	steps: number;
	/** Tokens sent as context across those calls: uncached, cache read and written. */
	contextTokens: number;
	/** Estimated dollars spent writing the context to the cache. */
	cacheWriteUsd: number;
}

export function emptyStepStats(): StepStats {
	return { steps: 0, contextTokens: 0, cacheWriteUsd: 0 };
}

export function addStep(
	stats: StepStats,
	entry: Pick<
		UsageLogEntry,
		"uncachedInput" | "cachedInput" | "cacheWrite5m" | "cacheWrite1h"
	>,
	cacheWriteUsd: number,
): void {
	stats.steps += 1;
	stats.contextTokens +=
		entry.uncachedInput +
		entry.cachedInput +
		entry.cacheWrite5m +
		entry.cacheWrite1h;
	stats.cacheWriteUsd += cacheWriteUsd;
}
