import { describe, expect, it, mock } from "bun:test";
import type { RustHostChats } from "../chat-agents/rustHostChats";
import type { HostDb } from "../db";
import { sendToAgent } from "./send-to-agent";
import type { TerminalAgentBinding } from "./types";

const rustSessionId = "rust:00000001-1234-4234-8234-123456789abc";
const chatBinding = {
	terminalId: "term-chat",
	workspaceId: "ws-1",
	agentId: "claude",
	chatSessionId: rustSessionId,
	startedAt: 1,
} as TerminalAgentBinding;

function setup(binding = chatBinding) {
	const rustSend = mock(async (_message: unknown) => ({
		sessionId: rustSessionId,
	}));
	const send = (overrides: Partial<Parameters<typeof sendToAgent>[0]> = {}) =>
		sendToAgent({
			terminalId: "term-chat",
			workspaceId: "ws-1",
			text: "In shipping.ts:L1: lower the threshold",
			submit: true,
			db: {} as HostDb,
			terminalAgentStore: {
				get: () => undefined,
				getChat: (terminalId) =>
					terminalId === "term-chat" ? binding : undefined,
			},
			rustChats: { send: rustSend } as unknown as RustHostChats,
			...overrides,
		});
	return { rustSend, send };
}

describe("sendToAgent", () => {
	it("sends through the Rust host that runs the chat", async () => {
		const { rustSend, send } = setup();
		expect(await send()).toEqual({ success: true });
		expect(rustSend.mock.calls[0]?.[0]).toEqual({
			workspaceId: "ws-1",
			sessionId: rustSessionId,
			prompt: "In shipping.ts:L1: lower the threshold",
		});

		rustSend.mockImplementationOnce(async () => {
			throw new Error("This chat is closed.");
		});
		expect(await send()).toEqual({
			kind: "SESSION_NOT_ACTIVE",
			error: "This chat is closed.",
		});
	});

	it("waits for delivery ownership before it sends", async () => {
		const { rustSend, send } = setup();
		expect(
			await send({ acquireDelivery: async () => ({ isValid: () => false }) }),
		).toEqual({
			kind: "SESSION_NOT_ACTIVE",
			error: "Delivery ownership changed",
		});
		const cancelled = new AbortController();
		cancelled.abort();
		expect(await send({ signal: cancelled.signal })).toMatchObject({
			kind: "SESSION_NOT_ACTIVE",
			error: "Delivery was cancelled",
		});
		expect(rustSend).not.toHaveBeenCalled();
	});

	it("reports a chat no Rust host runs as stopped", async () => {
		const { rustSend, send } = setup({
			...chatBinding,
			chatSessionId: "node-chat",
		});
		expect(await send()).toMatchObject({ kind: "SESSION_NOT_ACTIVE" });
		expect(await setup().send({ rustChats: undefined })).toMatchObject({
			kind: "SESSION_NOT_ACTIVE",
		});
		expect(rustSend).not.toHaveBeenCalled();
	});

	it("refuses to leave unsent text in a chat", async () => {
		const { rustSend, send } = setup();
		expect(await send({ submit: false })).toMatchObject({
			kind: "CHAT_NEEDS_SUBMITTED_TEXT",
		});
		expect(rustSend).not.toHaveBeenCalled();
	});

	it("refuses a chat from another workspace", async () => {
		const { rustSend, send } = setup();
		expect(await send({ workspaceId: "ws-2" })).toMatchObject({
			kind: "SESSION_WRONG_WORKSPACE",
		});
		expect(rustSend).not.toHaveBeenCalled();
	});

	it("uses the terminal path for a terminal agent", async () => {
		const { rustSend, send } = setup();
		expect(await send({ terminalId: "term-shell" })).toMatchObject({
			kind: "SESSION_NOT_ACTIVE",
			error: "No agent is running in this terminal",
		});
		expect(rustSend).not.toHaveBeenCalled();
	});
});
