import { describe, expect, it, mock } from "bun:test";
import type { ChatRuntime } from "@organon/chat-runtime";
import { promptChatSession } from "./promptChatSession";

function runtime() {
	const prompt = mock((_input: unknown) => ({ itemId: "i", queued: false }));
	return {
		prompt,
		runtime: {
			commands: { prompt },
			live: { get: () => ({ state: { status: "idle" } }) },
		} as unknown as ChatRuntime,
	};
}

describe("promptChatSession", () => {
	it("sends the text to the chat once delivery is acquired", async () => {
		const { prompt, runtime: chat } = runtime();
		await promptChatSession({
			runtime: chat,
			chatSessionId: "chat-1",
			text: "Fix the heading",
			acquireDelivery: async () => ({ isValid: () => true }),
			signal: new AbortController().signal,
		});
		expect(prompt.mock.calls[0]?.[0]).toMatchObject({
			sessionId: "chat-1",
			content: [{ type: "text", text: "Fix the heading" }],
		});
	});

	it("sends nothing when delivery ownership was lost", async () => {
		const { prompt, runtime: chat } = runtime();
		await expect(
			promptChatSession({
				runtime: chat,
				chatSessionId: "chat-1",
				text: "Fix the heading",
				acquireDelivery: async () => null,
				signal: new AbortController().signal,
			}),
		).rejects.toThrow();
		expect(prompt).not.toHaveBeenCalled();
	});

	it("sends nothing when the acquired delivery is no longer valid", async () => {
		const { prompt, runtime: chat } = runtime();
		await expect(
			promptChatSession({
				runtime: chat,
				chatSessionId: "chat-1",
				text: "Fix the heading",
				acquireDelivery: async () => ({ isValid: () => false }),
				signal: new AbortController().signal,
			}),
		).rejects.toThrow();
		expect(prompt).not.toHaveBeenCalled();
	});

	it("starts a stopped chat's agent again, resuming its session, before sending", async () => {
		const calls: string[] = [];
		const continueSession = mock((input: unknown) => {
			calls.push("continue");
			return { sessionId: "chat-1", epoch: 1, input };
		});
		const prompt = mock((_input: unknown) => {
			calls.push("prompt");
			return { itemId: "i", queued: false };
		});
		const chat = {
			commands: { prompt, continueSession },
			live: { get: () => null },
			sessions: {
				get: () => ({
					sessionId: "chat-1",
					scopeId: "ws-1",
					harnessSessionId: "agent-session-1",
					closedAt: 0,
				}),
			},
		} as unknown as ChatRuntime;
		await promptChatSession({
			runtime: chat,
			chatSessionId: "chat-1",
			text: "Fix the heading",
			acquireDelivery: async () => ({ isValid: () => true }),
			signal: new AbortController().signal,
			resolveCwd: (workspaceId) => `/work/${workspaceId}`,
		});
		expect(continueSession.mock.calls[0]?.[0]).toEqual({
			sessionId: "chat-1",
			harnessSessionId: "agent-session-1",
			cwd: "/work/ws-1",
		});
		expect(calls).toEqual(["continue", "prompt"]);
	});

	it("does not bring back a chat that was closed", async () => {
		const continueSession = mock(() => ({ sessionId: "chat-1", epoch: 1 }));
		const prompt = mock(() => {
			throw new Error("chat session chat-1 is not running");
		});
		const chat = {
			commands: { prompt, continueSession },
			live: { get: () => null },
			sessions: {
				get: () => ({
					sessionId: "chat-1",
					scopeId: "ws-1",
					harnessSessionId: "agent-session-1",
					closedAt: 1_700_000_000_000,
				}),
			},
		} as unknown as ChatRuntime;
		await expect(
			promptChatSession({
				runtime: chat,
				chatSessionId: "chat-1",
				text: "Fix the heading",
				acquireDelivery: async () => ({ isValid: () => true }),
				signal: new AbortController().signal,
				resolveCwd: () => "/work/ws-1",
			}),
		).rejects.toThrow("is not running");
		expect(continueSession).not.toHaveBeenCalled();
	});
});
