import { describe, expect, test } from "bun:test";
import { failedChatLaunches } from "./failedChatLaunches";

const chat = {
	agent: "cfg-agy",
	prompt: "Fix the build",
	surface: "chat" as const,
};
const configs = [{ id: "cfg-agy", presetId: "agy" }];

describe("failedChatLaunches", () => {
	test("a chat that surely did not start opens again with its prompt", () => {
		const failed = failedChatLaunches({
			launches: [{ ...chat, model: "flash" }],
			results: [{ ok: false, error: "cannot start here", notStarted: true }],
			configs,
		});
		expect(failed.notices).toEqual([]);
		expect(failed.retry).toEqual([
			{
				terminalId: expect.any(String),
				sessionId: null,
				agent: { id: "agy", configId: "cfg-agy" },
				pendingPrompt: "Fix the build",
				chatModelId: "flash",
			},
		]);
	});

	test("a chat that may be running starts nothing and keeps its prompt to copy", () => {
		const failed = failedChatLaunches({
			launches: [chat],
			results: [
				{ ok: false, error: "Could not confirm that the agent started" },
			],
			configs,
		});
		expect(failed.retry).toEqual([]);
		expect(failed.notices).toEqual([
			{
				prompt: "Fix the build",
				error: "Could not confirm that the agent started",
				confirmed: false,
			},
		]);
	});

	test("started chats, terminal launches, chats with attachments and chats this app cannot open are not opened again", () => {
		const failed = failedChatLaunches({
			launches: [
				chat,
				{ agent: "aider", prompt: "x" },
				{ agent: "aider", prompt: "y", surface: "chat" },
				{ ...chat, prompt: "", attachmentIds: ["a1"] },
			],
			results: [
				{ ok: true },
				{ ok: false, error: "no shell", notStarted: true },
				{ ok: false, error: "no chat", notStarted: true },
				{ ok: false, error: "cannot start here", notStarted: true },
			],
			configs,
		});
		expect(failed.retry).toEqual([]);
		expect(failed.notices).toEqual([
			{ prompt: "y", error: "no chat", confirmed: true },
			{ prompt: "", error: "cannot start here", confirmed: true },
		]);
	});
});
