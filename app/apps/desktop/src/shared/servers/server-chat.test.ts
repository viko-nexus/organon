import { describe, expect, test } from "bun:test";
import { serverChatCommand } from "./server-chat";

describe("serverChatCommand", () => {
	test("starts Claude Code with the prompt as one quoted argument", () => {
		expect(serverChatCommand("Look at the server web-1.")).toBe(
			"claude 'Look at the server web-1.'",
		);
	});

	test("keeps quotes, dollars and backticks as text, and newlines as spaces", () => {
		expect(serverChatCommand("Organon's $HOME `id`\nnext")).toBe(
			"claude 'Organon'\\''s $HOME `id` next'",
		);
	});
});
