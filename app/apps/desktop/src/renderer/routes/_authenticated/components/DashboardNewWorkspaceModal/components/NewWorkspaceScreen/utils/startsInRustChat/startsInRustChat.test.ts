import { expect, test } from "bun:test";
import { startsInRustChat } from "./startsInRustChat";

const chat = {
	opensAsChat: true,
	presetId: "claude",
	attachments: 0,
	mode: null,
};

test("a plain chat launch of an agent Rust runs starts there", () => {
	for (const presetId of ["claude", "codex", "opencode"]) {
		expect(startsInRustChat({ ...chat, presetId })).toBe(true);
	}
});

test("an attachment, a start mode, a terminal or another agent goes to Node", () => {
	expect(startsInRustChat({ ...chat, attachments: 1 })).toBe(false);
	expect(startsInRustChat({ ...chat, mode: "plan" })).toBe(false);
	expect(startsInRustChat({ ...chat, opensAsChat: false })).toBe(false);
	for (const presetId of ["agy", "gemini", "pi", null]) {
		expect(startsInRustChat({ ...chat, presetId })).toBe(false);
	}
});
