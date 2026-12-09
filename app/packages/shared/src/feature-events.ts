import { appendFileSync, mkdirSync } from "node:fs";
import path from "node:path";
import { rotateLogIfOversized } from "./rotating-log";

/** Events kept in `$ORGANON_HOME_DIR/events.jsonl` for tracking and analysis. */
export const FEATURE_EVENT_NAMES = [
	"agent_switch",
	"account_switch",
	"usage_limit_shown",
	"usage_limit_action",
	"cache_guard_shown",
	"cache_guard_action",
	"chat_agents_stopped_idle",
	"window_ipc_dead",
	"window_ipc_dead_action",
	"memory_reviewed",
	"memory_review_skipped",
] as const;

export type FeatureEventName = (typeof FEATURE_EVENT_NAMES)[number];
export type FeatureEventData = Record<string, string | number | boolean | null>;

const MAX_EVENTS_BYTES = 5 * 1024 * 1024;

/**
 * Appends one JSON line on this Mac; nothing is sent anywhere. Best effort:
 * a failed write never breaks the feature being recorded.
 */
export function appendFeatureEvent(
	homeDir: string | undefined,
	event: FeatureEventName,
	data: FeatureEventData = {},
	now: Date = new Date(),
): void {
	if (!homeDir) return;
	const file = path.join(homeDir, "events.jsonl");
	try {
		mkdirSync(homeDir, { recursive: true, mode: 0o700 });
		rotateLogIfOversized(file, MAX_EVENTS_BYTES);
		appendFileSync(
			file,
			`${JSON.stringify({ ...data, at: now.toISOString(), event })}\n`,
			{ mode: 0o600 },
		);
	} catch {
		// Best effort.
	}
}
