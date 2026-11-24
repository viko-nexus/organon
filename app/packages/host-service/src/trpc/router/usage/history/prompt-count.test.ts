import { afterAll, describe, expect, test } from "bun:test";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { UsageLogEntry } from "./parse";
import { parseClaudeLogFile } from "./parse";

const root = mkdtempSync(join(tmpdir(), "usage-prompts-"));
afterAll(() => rmSync(root, { recursive: true, force: true }));

const at = (minute: number) =>
	new Date(Date.UTC(2026, 10, 24, 10, minute)).toISOString();

function line(value: unknown): string {
	return JSON.stringify(value);
}

describe("parseClaudeLogFile prompt counts", () => {
	test("counts the prompts the owner typed, not tool results, reminders or meta lines", async () => {
		const path = join(root, "session-a.jsonl");
		writeFileSync(
			path,
			[
				line({
					type: "user",
					timestamp: at(0),
					message: { role: "user", content: "fix the login bug" },
				}),
				line({
					type: "user",
					timestamp: at(1),
					message: {
						role: "user",
						content: [{ type: "tool_result", tool_use_id: "x", content: "ok" }],
					},
				}),
				line({
					type: "user",
					timestamp: at(2),
					message: {
						role: "user",
						content: "<system-reminder>x</system-reminder>",
					},
				}),
				line({
					type: "user",
					timestamp: at(3),
					isMeta: true,
					message: { role: "user", content: "meta" },
				}),
				line({
					type: "user",
					timestamp: at(4),
					message: {
						role: "user",
						content: [{ type: "text", text: "now run the tests" }],
					},
				}),
				line({
					type: "user",
					timestamp: "2026-11-01T00:00:00Z",
					message: { role: "user", content: "old prompt" },
				}),
			].join("\n"),
		);
		const counts = new Map<string, number>();
		const out: UsageLogEntry[] = [];
		await parseClaudeLogFile(
			{ path, mtimeMs: Date.now() },
			new Map(),
			Date.UTC(2026, 10, 20),
			out,
			new Map(),
			counts,
		);
		expect(counts.get("session-a")).toBe(2);
	});
});
