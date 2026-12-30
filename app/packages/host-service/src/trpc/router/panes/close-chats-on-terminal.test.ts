import { describe, expect, test } from "bun:test";
import { TerminalAgentStore } from "../../../terminal-agents";
import { closeChatsOnTerminal } from "./close-chats-on-terminal";

function rustHost() {
	const closed: Array<{ sessionId: string; userClosed?: boolean }> = [];
	const ctx = {
		terminalAgentStore: new TerminalAgentStore(),
		runtime: {
			rustChats: {
				close: async (input: { sessionId: string; userClosed?: boolean }) => {
					closed.push(input);
				},
			},
		},
	} as unknown as Parameters<typeof closeChatsOnTerminal>[0];
	return { ctx, closed };
}

describe("closeChatsOnTerminal", () => {
	test("stops the chat the Rust host runs on that terminal", async () => {
		const { ctx, closed } = rustHost();
		const sessionId = "rust:33333333-3333-4333-8333-333333333333";
		ctx.terminalAgentStore.recordChatEvent({
			terminalId: "t1",
			workspaceId: "ws",
			agentId: "claude",
			chatSessionId: sessionId,
			eventType: "Stop",
			occurredAt: 1,
		});
		await closeChatsOnTerminal(ctx, "other", "t1");
		expect(closed).toEqual([]);
		await closeChatsOnTerminal(ctx, "ws", "t1");
		expect(closed).toEqual([{ sessionId, userClosed: true }]);
	});

	test("leaves a terminal with no Rust chat alone", async () => {
		const { ctx, closed } = rustHost();
		ctx.terminalAgentStore.recordChatEvent({
			terminalId: "t1",
			workspaceId: "ws",
			agentId: "claude",
			chatSessionId: "node-chat",
			eventType: "Stop",
			occurredAt: 1,
		});
		await closeChatsOnTerminal(ctx, "ws", "t1");
		await closeChatsOnTerminal(ctx, "ws", "t2");
		expect(closed).toEqual([]);
	});

	test("does nothing on a host without chat", async () => {
		const ctx = {
			runtime: {},
			terminalAgentStore: new TerminalAgentStore(),
		} as unknown as Parameters<typeof closeChatsOnTerminal>[0];
		await closeChatsOnTerminal(ctx, "ws", "t1");
	});
});
