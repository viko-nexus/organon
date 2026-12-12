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
			"claude:",
			"claude:/Users/x/.claude-work",
			"9router",
			"9router:cc/claude-opus-4-8",
			"agy",
		]) {
			expect(backupItemKey(backupItemFromKey(key))).toBe(key);
		}
	});

	test("no account the agent store refuses: the system login is named, not empty", () => {
		expect(backupItemFromKey("claude:").providerAccountId).toBe("system-login");
		expect(backupItemFromKey("codex").providerAccountId).toBeNull();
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
