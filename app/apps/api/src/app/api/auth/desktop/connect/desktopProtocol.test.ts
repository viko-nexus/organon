import { describe, expect, test } from "bun:test";

import { isDesktopProtocol } from "./desktopProtocol";

describe("isDesktopProtocol", () => {
	test("accepts the schemes the desktop registers", () => {
		expect(isDesktopProtocol("organon")).toBe(true);
		expect(isDesktopProtocol("organon-dev")).toBe(true);
		expect(isDesktopProtocol("organon-my-worktree2")).toBe(true);
		expect(isDesktopProtocol("Organon")).toBe(true);
	});

	test("rejects anything that could redirect the token elsewhere", () => {
		expect(isDesktopProtocol("https")).toBe(false);
		expect(isDesktopProtocol("https://attacker.example/?x=")).toBe(false);
		expect(isDesktopProtocol("organon://evil")).toBe(false);
		expect(isDesktopProtocol("organon-")).toBe(false);
		expect(isDesktopProtocol("organons")).toBe(false);
		expect(isDesktopProtocol("javascript")).toBe(false);
		expect(isDesktopProtocol("")).toBe(false);
	});
});
