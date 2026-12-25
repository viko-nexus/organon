import { expect, test } from "bun:test";
import { chatPaneTitleText } from "./chatPaneTitleText";

const names = { chatName: "Fix the login", providerLabel: "Claude · Work" };

test("with the look off, the title names the agent", () => {
	expect(
		chatPaneTitleText({ chatLook: false, fallback: "Chat", ...names }),
	).toEqual({ text: "Claude · Work", tooltip: "Claude · Work" });
	expect(
		chatPaneTitleText({ chatLook: false, fallback: "Chat", chatName: "Fix" }),
	).toEqual({ text: "Fix", tooltip: "Fix" });
});

test("with the look on, the title names the chat and the agent moves to the tooltip", () => {
	expect(
		chatPaneTitleText({ chatLook: true, fallback: "Chat", ...names }),
	).toEqual({
		text: "Fix the login",
		tooltip: "Claude · Work · Fix the login",
	});
	expect(
		chatPaneTitleText({
			chatLook: true,
			fallback: "Chat",
			providerLabel: "Codex",
		}),
	).toEqual({ text: "Codex", tooltip: "Codex" });
	expect(chatPaneTitleText({ chatLook: true, fallback: "Chat" })).toEqual({
		text: "Chat",
		tooltip: "Chat",
	});
});
