import type { MessagesMode } from "./settings";

export interface RuntimeInput {
	enabled: boolean;
	mode: MessagesMode;
	/** A webview exists for the service. */
	loaded: boolean;
	/** The service is on screen now. */
	shown: boolean;
	now: number;
	/** Last time the service was shown, or woke up; null when never. */
	activeSince: number | null;
	/** When the service went to sleep in this run; null when it never slept. */
	sleptAt: number | null;
	/** It woke on its own, to check for messages, and was not shown since. */
	backgroundWake: boolean;
	sleepAfterMs: number;
	wakeEveryMs: number;
}

export type RuntimeAction = "load" | "sleep" | null;

/**
 * How long a service that woke only to check for messages stays loaded: long
 * enough to sync its unread count, without holding a few hundred MB for the
 * whole idle time.
 */
export const BACKGROUND_WAKE_MS = 3 * 60_000;

/** Port of Ferdium's ServicesStore._serviceMaintenance hibernation rules. */
export function decideMessagesRuntime(input: RuntimeInput): RuntimeAction {
	if (!input.enabled) return input.loaded ? "sleep" : null;
	if (input.shown) return input.loaded ? null : "load";
	switch (input.mode) {
		case "always":
			return input.loaded ? null : "load";
		case "manual":
			return null;
		case "saver": {
			if (input.loaded) {
				const idleFor = input.now - (input.activeSince ?? input.now);
				const stayFor = input.backgroundWake
					? Math.min(input.sleepAfterMs, BACKGROUND_WAKE_MS)
					: input.sleepAfterMs;
				return idleFor >= stayFor ? "sleep" : null;
			}
			if (input.sleptAt === null) return "load";
			return input.now - input.sleptAt >= input.wakeEveryMs ? "load" : null;
		}
	}
}
