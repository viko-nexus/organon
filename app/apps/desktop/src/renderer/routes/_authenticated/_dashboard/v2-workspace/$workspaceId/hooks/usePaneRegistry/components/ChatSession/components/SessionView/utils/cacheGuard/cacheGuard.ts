/** Claude Code writes its prompt cache with a 1-hour lifetime (measured in the owner's transcripts, 2026-12-02). */
export const CACHE_TTL_MS = 60 * 60_000;
const WARN_BEFORE_MS = 10 * 60_000;
/** Below this, rebuilding the cache costs little. */
export const MIN_CONTEXT_TOKENS = 100_000;

/**
 * Minutes left on a large idle chat's prompt cache, in its last ten minutes;
 * null otherwise. After it expires the next message re-reads the whole
 * context at full price, so this is the moment to compact or move on.
 */
export function cacheGuard({
	contextUsed,
	idleSinceMs,
	now,
}: {
	contextUsed: number;
	/** When the last turn ended; null while one runs. */
	idleSinceMs: number | null;
	now: number;
}): { minutesLeft: number } | null {
	if (idleSinceMs === null || contextUsed < MIN_CONTEXT_TOKENS) return null;
	const left = idleSinceMs + CACHE_TTL_MS - now;
	if (left <= 0 || left > WARN_BEFORE_MS) return null;
	return { minutesLeft: Math.ceil(left / 60_000) };
}
