import { describe, expect, test } from "bun:test";
import {
	accountActions,
	addAccountAction,
	addsOwnLogin,
} from "./accountActions";

describe("accountActions", () => {
	test("an account Organon added can be switched and removed", () => {
		expect(
			accountActions({ agent: "codex", selection: "codex-eksant-gmail-com" }),
		).toEqual({
			switchSignIn: { enabled: true },
			remove: { enabled: true },
		});
	});

	test("the agent's own sign-in can be switched but not removed from Organon", () => {
		expect(accountActions({ agent: "claude", selection: null })).toEqual({
			switchSignIn: { enabled: true },
			remove: { enabled: false, reason: "agent_own_login" },
		});
		expect(accountActions({ agent: "codex", selection: null }).remove).toEqual({
			enabled: false,
			reason: "agent_own_login",
		});
	});

	test("a provider that signs in only in its own app shows both actions, explained", () => {
		for (const agent of ["agy", "grok", "opencode"] as const) {
			expect(accountActions({ agent, selection: null })).toEqual({
				switchSignIn: { enabled: false, reason: "signs_in_elsewhere" },
				remove: { enabled: false, reason: "signs_in_elsewhere" },
			});
		}
	});
});

describe("addAccountAction", () => {
	test("Claude Code and Codex add accounts from Organon", () => {
		expect(addAccountAction("claude")).toEqual({ enabled: true });
		expect(addAccountAction("codex")).toEqual({ enabled: true });
	});

	test("other providers show the button, explained", () => {
		expect(addAccountAction("agy")).toEqual({
			enabled: false,
			reason: "signs_in_elsewhere",
		});
	});
});

describe("addsOwnLogin", () => {
	test("the first account of an agent becomes its own sign-in", () => {
		expect(
			addsOwnLogin(
				[{ agent: "codex", selection: "/Users/me/.codex-work" }],
				"codex",
			),
		).toBe(true);
		expect(addsOwnLogin([], "claude")).toBe(true);
	});

	test("once the agent has its own sign-in, more accounts get profiles", () => {
		expect(addsOwnLogin([{ agent: "claude", selection: null }], "claude")).toBe(
			false,
		);
	});
});
