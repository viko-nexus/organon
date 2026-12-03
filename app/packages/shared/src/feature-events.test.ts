import { describe, expect, test } from "bun:test";
import { mkdtempSync, readFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { appendFeatureEvent } from "./feature-events";

describe("appendFeatureEvent", () => {
	test("appends one JSON line per event; data cannot override at or event", () => {
		const home = mkdtempSync(path.join(tmpdir(), "feature-events-"));
		const now = new Date("2026-12-03T10:00:00.000Z");
		appendFeatureEvent(
			home,
			"agent_switch",
			{ from: "claude", to: "codex", event: "x" },
			now,
		);
		appendFeatureEvent(home, "cache_guard_shown", {}, now);
		const lines = readFileSync(path.join(home, "events.jsonl"), "utf8")
			.trim()
			.split("\n")
			.map((line) => JSON.parse(line));
		expect(lines).toEqual([
			{
				from: "claude",
				to: "codex",
				event: "agent_switch",
				at: now.toISOString(),
			},
			{ event: "cache_guard_shown", at: now.toISOString() },
		]);
	});

	test("does nothing without a home folder", () => {
		expect(() => appendFeatureEvent(undefined, "agent_switch")).not.toThrow();
	});
});
