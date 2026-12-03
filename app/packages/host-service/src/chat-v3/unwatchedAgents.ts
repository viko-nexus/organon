import { appendFeatureEvent } from "@organon/shared/feature-events";

const MINUTE_MS = 60 * 1000;

/**
 * Looks every minute for chat agents that rested with no pane showing them
 * long enough, and stops them. Returns a function that ends the schedule.
 */
export function scheduleUnwatchedAgentStop(
	sweep: () => Promise<string[]>,
	{ everyMs = MINUTE_MS } = {},
): () => void {
	const interval = setInterval(() => {
		void sweep()
			.then((stopped) => {
				if (stopped.length > 0) {
					console.log(
						`[chat-v3] stopped ${stopped.length} unwatched chat agent(s)`,
					);
					appendFeatureEvent(
						process.env.ORGANON_HOME_DIR,
						"chat_agents_stopped_idle",
						{ count: stopped.length },
					);
				}
			})
			.catch((error: unknown) =>
				console.warn("[chat-v3] unwatched agent sweep failed:", error),
			);
	}, everyMs);
	interval.unref?.();
	return () => clearInterval(interval);
}
