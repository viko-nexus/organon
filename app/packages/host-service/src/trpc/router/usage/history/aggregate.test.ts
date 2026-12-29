import { describe, expect, mock, test } from "bun:test";
import type { UsageLogEntry } from "./parse";

const at = Date.now();
const entry = (sessionId: string): UsageLogEntry => ({
	agent: "claude",
	model: "claude-opus-4-5",
	timestampMs: at,
	cwd: "/w/organon",
	sessionId,
	uncachedInput: 10,
	cachedInput: 100,
	cacheWrite5m: 0,
	cacheWrite1h: 0,
	output: 1,
	reasoningOutput: 0,
});

// No transcripts are read: the collector hands back fixed entries.
mock.module("./entries", () => ({
	collectUsageEntries: async () => ({
		entries: [
			entry("main-session"),
			entry("main-session"),
			entry("agent-a215b40e39ac3b7fd"),
			entry("agent-a215b40e39ac3b7fd"),
			entry("agent-a215b40e39ac3b7fd"),
		],
		sessionLabels: new Map(),
		promptCounts: new Map([["main-session", 1]]),
		scannedFiles: 2,
	}),
}));

const { computeUsageHistory } = await import("./aggregate");

describe("computeUsageHistory step stats", () => {
	test("Claude sub-agent sessions stay out of steps per prompt", async () => {
		const history = await computeUsageHistory(1, [
			{ prefix: "/w/organon", label: "organon", kind: "project" },
		]);
		const detail = history.projectDetails.organon;
		expect(detail?.stepStats).toMatchObject({
			steps: 5,
			promptSteps: 2,
			subagentSteps: 3,
		});
		expect(detail?.days[0]).toMatchObject({ steps: 5, subagentSteps: 3 });
		const sessions = Object.fromEntries(
			(detail?.sessions ?? []).map((s) => [
				s.id,
				[s.promptSteps, s.subagentSteps],
			]),
		);
		expect(sessions).toEqual({
			"main-session": [2, 0],
			"agent-a215b40e39ac3b7fd": [0, 3],
		});
	});
});
