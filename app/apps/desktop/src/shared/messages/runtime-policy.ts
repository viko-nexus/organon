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
	/** Its badge, read before it slept, shows unread messages. */
	hasUnread: boolean;
	/** Last time the user came back to the app; null when not yet. */
	returnedAt: number | null;
}

export type RuntimeAction = "load" | "sleep" | null;

/**
 * How long a service that woke only to check for messages stays loaded: long
 * enough to sync its unread count, without holding a few hundred MB for the
 * whole idle time.
 */
export const BACKGROUND_WAKE_MS = 3 * 60_000;

/**
 * How often a sleeping service whose badge shows unread messages wakes, so a
 * chat read on the phone leaves the badge soon.
 */
export const UNREAD_WAKE_MS = 5 * 60_000;

/** A service that slept for less than this does not wake when the user comes back. */
export const RETURN_WAKE_MIN_SLEEP_MS = 60_000;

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
			const asleepFor = input.now - input.sleptAt;
			if (
				input.hasUnread &&
				input.returnedAt !== null &&
				input.returnedAt > input.sleptAt &&
				asleepFor >= RETURN_WAKE_MIN_SLEEP_MS
			) {
				return "load";
			}
			const wakeEvery = input.hasUnread
				? Math.min(input.wakeEveryMs, UNREAD_WAKE_MS)
				: input.wakeEveryMs;
			return asleepFor >= wakeEvery ? "load" : null;
		}
	}
}
