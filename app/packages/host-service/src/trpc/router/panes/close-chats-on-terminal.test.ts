import { describe, expect, test } from "bun:test";
import { TerminalAgentStore } from "../../../terminal-agents";
import { closeChatsOnTerminal } from "./close-chats-on-terminal";

function runtimeWith(
	sessions: Array<{
		sessionId: string;
		terminalId: string | null;
		live: boolean;
	}>,
) {
	const closed: Array<{ sessionId: string; userClosed?: boolean }> = [];
	const ctx = {
		terminalAgentStore: new TerminalAgentStore(),
		runtime: {
			rustChats: {
				close: async (input: { sessionId: string; userClosed?: boolean }) => {
					closed.push(input);
				},
			},
			chat: () => ({
				commands: {
					listSessions: () => sessions,
					closeSession: async (input: {
						sessionId: string;
						userClosed?: boolean;
					}) => {
						closed.push(input);
					},
				},
			}),
		},
	} as unknown as Parameters<typeof closeChatsOnTerminal>[0];
	return { ctx, closed };
}

describe("closeChatsOnTerminal", () => {
	test("stops the live chats on the pane's terminal as closed by a person", async () => {
		const { ctx, closed } = runtimeWith([
			{ sessionId: "on-pane", terminalId: "t1", live: true },
			{ sessionId: "stopped", terminalId: "t1", live: false },
			{ sessionId: "elsewhere", terminalId: "t2", live: true },
		]);
		await closeChatsOnTerminal(ctx, "ws", "t1");
		expect(closed).toEqual([{ sessionId: "on-pane", userClosed: true }]);
	});

	test("matches a chat with no terminal by its session id, as its pane shows it", async () => {
		const { ctx, closed } = runtimeWith([
			{ sessionId: "from-mobile", terminalId: null, live: true },
		]);
		await closeChatsOnTerminal(ctx, "ws", "from-mobile");
		expect(closed).toEqual([{ sessionId: "from-mobile", userClosed: true }]);
	});

	test("stops the chat the Rust host runs on that terminal", async () => {
		const { ctx, closed } = runtimeWith([]);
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

	test("does nothing on a host without chat", async () => {
		const ctx = {
			runtime: {},
			terminalAgentStore: new TerminalAgentStore(),
		} as unknown as Parameters<typeof closeChatsOnTerminal>[0];
		await closeChatsOnTerminal(ctx, "ws", "t1");
	});
});
