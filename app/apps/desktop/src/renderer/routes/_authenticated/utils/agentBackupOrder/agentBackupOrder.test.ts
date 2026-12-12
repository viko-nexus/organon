import { describe, expect, test } from "bun:test";
import {
	agentBackupKeys,
	backupItemFromKey,
	backupItemKey,
} from "./agentBackupOrder";

describe("agentBackupOrder", () => {
	test("provider list keys survive a round trip", () => {
		for (const key of [
			"codex",
			"claude:/Users/x/.claude-work",
			"9router",
			"9router:cc/claude-opus-4-8",
			"agy",
		]) {
			expect(backupItemKey(backupItemFromKey(key))).toBe(key);
		}
	});

	test("keys keep the stored order; none means the provider list decides", () => {
		expect(
			agentBackupKeys({
				automatic: true,
				order: [
					{ provider: "codex", model: "default" },
					{ provider: "9router", model: "cc/x" },
				],
			}),
		).toEqual(["codex", "9router:cc/x"]);
		expect(agentBackupKeys(null)).toBeNull();
		expect(agentBackupKeys({ automatic: false, order: [] })).toBeNull();
	});
});
