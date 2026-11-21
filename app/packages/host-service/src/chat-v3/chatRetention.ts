const MINUTE_MS = 60 * 1000;
const DAY_MS = 24 * 60 * MINUTE_MS;

/**
 * Runs the chat purge a minute after start, so startup is not slowed, and then
 * once a day. Returns a function that stops it.
 */
export function scheduleChatRetention(
	purge: () => number,
	{ firstDelayMs = MINUTE_MS, everyMs = DAY_MS } = {},
): () => void {
	const run = () => {
		try {
			const deleted = purge();
			if (deleted > 0) {
				console.log(
					`[chat-v3] deleted ${deleted} chat(s) past their retention`,
				);
			}
		} catch (error) {
			console.warn("[chat-v3] chat retention purge failed:", error);
		}
	};
	let interval: ReturnType<typeof setInterval> | null = null;
	const first = setTimeout(() => {
		run();
		interval = setInterval(run, everyMs);
		interval.unref?.();
	}, firstDelayMs);
	first.unref?.();
	return () => {
		clearTimeout(first);
		if (interval) clearInterval(interval);
	};
}
