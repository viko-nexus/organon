import { describe, expect, test } from "bun:test";
import { hasLapsedAgy, replaceAgentAccounts } from "./lapsed-recheck";
import type { UsageAccount } from "./types";

const account = (
	agent: UsageAccount["agent"],
	status: UsageAccount["status"],
) => ({ agent, status, accountKey: `${agent}:${status}` }) as UsageAccount;

describe("hasLapsedAgy", () => {
	test("is true only for an Antigravity account waiting for a renewed token", () => {
		expect(hasLapsedAgy([account("claude", "token_stale")])).toBe(false);
		expect(hasLapsedAgy([account("agy", "ok")])).toBe(false);
		expect(hasLapsedAgy([account("agy", "token_stale")])).toBe(true);
		expect(hasLapsedAgy([account("agy", "token_expired")])).toBe(true);
	});
});

describe("replaceAgentAccounts", () => {
	test("swaps one agent's accounts and keeps the others in place", () => {
		const before = [
			account("claude", "ok"),
			account("agy", "token_stale"),
			account("opencode", "ok"),
		];
		expect(
			replaceAgentAccounts(before, "agy", [account("agy", "ok")]).map(
				(a) => `${a.agent}:${a.status}`,
			),
		).toEqual(["claude:ok", "agy:ok", "opencode:ok"]);
	});
});
