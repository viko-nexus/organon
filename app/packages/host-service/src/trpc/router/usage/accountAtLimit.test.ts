import { describe, expect, it } from "bun:test";
import type { UsageAccount } from "./types";
import { accountAtLimit } from "./usage";

function account(
	agent: UsageAccount["agent"],
	selection: string | null,
	usedPercent: number,
): UsageAccount {
	return {
		agent,
		selection,
		windows: [{ id: "w", label: "5h", usedPercent, resetsAt: null }],
	} as UsageAccount;
}

describe("accountAtLimit", () => {
	const accounts = [
		account("claude", null, 100),
		account("claude", "/profiles/work", 20),
		account("agy", null, 100),
	];

	it("reads the default Claude login, or the chosen profile", () => {
		const none = { claudeConfigDir: null, codexHome: null };
		expect(accountAtLimit(accounts, "claude", none)).toBe(true);
		expect(
			accountAtLimit(accounts, "claude", {
				...none,
				claudeConfigDir: "/profiles/work",
			}),
		).toBe(false);
	});

	it("uses the only account of other providers, and is false with no reading", () => {
		const none = { claudeConfigDir: null, codexHome: null };
		expect(accountAtLimit(accounts, "agy", none)).toBe(true);
		expect(accountAtLimit(accounts, "codex", none)).toBe(false);
	});
});
