import { describe, expect, test } from "bun:test";
import { openAtLoginState } from "./open-at-login";

describe("openAtLoginState", () => {
	test("is on only when macOS has the item enabled", () => {
		expect(openAtLoginState({ openAtLogin: true, status: "enabled" })).toEqual({
			enabled: true,
			needsApproval: false,
		});
		expect(
			openAtLoginState({ openAtLogin: false, status: "not-registered" }),
		).toEqual({
			enabled: false,
			needsApproval: false,
		});
	});

	test("asks for approval when macOS holds the item back", () => {
		expect(
			openAtLoginState({ openAtLogin: false, status: "requires-approval" }),
		).toEqual({ enabled: false, needsApproval: true });
	});

	test("falls back to openAtLogin where there is no status", () => {
		expect(openAtLoginState({ openAtLogin: true })).toEqual({
			enabled: true,
			needsApproval: false,
		});
	});
});
