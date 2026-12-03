import { describe, expect, it } from "bun:test";
import {
	expandFallbackOrder,
	fallbackAccountKey,
	fallbackRank,
	switchableAccounts,
} from "./fallbackOrder";

const MAX = { agent: "claude", selection: null };
const TEAM = { agent: "claude", selection: "/Users/me/.claude-team" };
const CODEX = { agent: "codex", selection: null };

describe("fallbackAccountKey", () => {
	it("names a login by its agent and profile folder", () => {
		expect(fallbackAccountKey(MAX)).toBe("claude:");
		expect(fallbackAccountKey(TEAM)).toBe("claude:/Users/me/.claude-team");
	});
});

describe("switchableAccounts", () => {
	it("keeps Claude and Codex logins that can run, one per folder, the system login first", () => {
		const accounts = switchableAccounts([
			{ ...TEAM, status: "ok" },
			{ ...MAX, status: "ok" },
			{ ...MAX, status: "token_stale" },
			{ agent: "claude", selection: "/gone", status: "signed_out" },
			{ agent: "claude", selection: "/lapsed", status: "token_expired" },
			{ agent: "agy", selection: null, status: "ok" },
			{ ...CODEX, status: "ok" },
		]);
		expect(accounts.map(fallbackAccountKey)).toEqual([
			"claude:",
			"codex:",
			"claude:/Users/me/.claude-team",
		]);
		expect(accounts[0]?.status).toBe("ok");
	});
});

describe("expandFallbackOrder", () => {
	const ORDER = ["9router", "claude", "codex", "agy"];

	it("shows a provider with two logins as its logins, in place of an old plain key", () => {
		expect(expandFallbackOrder(ORDER, [MAX, TEAM, CODEX])).toEqual([
			"9router",
			"claude:",
			"claude:/Users/me/.claude-team",
			"codex",
			"agy",
		]);
	});

	it("leaves an order alone when no provider has two logins", () => {
		expect(expandFallbackOrder(ORDER, [MAX, CODEX])).toEqual(ORDER);
		expect(expandFallbackOrder(ORDER, [])).toEqual(ORDER);
	});

	it("keeps the logins where a saved order put them", () => {
		const saved = [
			"claude:/Users/me/.claude-team",
			"9router",
			"claude:",
			"codex",
		];
		expect(expandFallbackOrder(saved, [MAX, TEAM, CODEX])).toEqual(saved);
	});

	it("puts a new login after its provider's last entry, and drops no saved key", () => {
		const saved = ["claude:", "codex", "claude:/old", "agy"];
		expect(expandFallbackOrder(saved, [MAX, TEAM, CODEX])).toEqual([
			"claude:",
			"codex",
			"claude:/old",
			"claude:/Users/me/.claude-team",
			"agy",
		]);
	});

	it("leaves out a plain key whose logins the order all names; the logins keep their places", () => {
		const saved = [
			"claude:/Users/me/.claude-team",
			"claude",
			"codex",
			"claude:",
		];
		expect(expandFallbackOrder(saved, [MAX, TEAM])).toEqual([
			"claude:/Users/me/.claude-team",
			"codex",
			"claude:",
		]);
	});

	it("leaves out a provider that the order does not name", () => {
		expect(expandFallbackOrder(["codex", "agy"], [MAX, TEAM])).toEqual([
			"codex",
			"agy",
		]);
	});
});

describe("fallbackRank", () => {
	const order = ["9router", "claude:/team", "claude:", "agy", "codex"];
	it("ranks a login exactly, a provider by its plain key or first login", () => {
		expect(fallbackRank(order, "claude", "claude:")).toBe(2);
		expect(fallbackRank(order, "claude")).toBe(1);
		expect(fallbackRank(order, "agy")).toBe(3);
		expect(fallbackRank(order, "grok")).toBe(order.length);
	});
});
