const RETRY_MS = 5 * 60_000;
const RETRY_MAX_MS = 60 * 60_000;

/**
 * Spaces out reads that a provider refuses (429, 5xx): the wait doubles from
 * 5 minutes to an hour, also for a person who presses Refresh, and meanwhile
 * the refusal is the answer. Adapted from OpenBot's UsageReadGate (D-92).
 */
export function createReadGate<T>(now: () => number = Date.now) {
	const waits = new Map<
		string,
		{ failures: number; until: number; answer: T }
	>();
	return async (
		key: string,
		read: () => Promise<{ answer: T; refused: boolean }>,
	): Promise<T> => {
		const wait = waits.get(key);
		if (wait && now() < wait.until) return wait.answer;
		const { answer, refused } = await read();
		if (!refused) {
			waits.delete(key);
			return answer;
		}
		// A key is an access token, and a renewed one leaves its wait behind.
		for (const [old, { until }] of waits) {
			if (old !== key && until + RETRY_MAX_MS < now()) waits.delete(old);
		}
		const failures = (wait?.failures ?? 0) + 1;
		const delay = Math.min(RETRY_MS * 2 ** (failures - 1), RETRY_MAX_MS);
		waits.set(key, { failures, until: now() + delay, answer });
		return answer;
	};
}

export function isRefusal(status: number): boolean {
	return status === 429 || status >= 500;
}
