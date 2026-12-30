import { isRustSession } from "@organon/chat/core";
import type { RustHostChats } from "../chat-agents/rustHostChats";
import {
	sendAgentMessage,
	type TerminalSessionError,
} from "../terminal/terminal";
import { matchesAgentBinding } from "./matches-agent-binding";
import type { TerminalAgentStore } from "./store";

type TerminalAgentMessage = Parameters<typeof sendAgentMessage>[0];

export async function sendToAgent({
	rustChats,
	...input
}: Omit<TerminalAgentMessage, "terminalAgentStore"> & {
	terminalAgentStore: Pick<TerminalAgentStore, "get" | "getChat">;
	rustChats?: RustHostChats;
}): Promise<{ success: true } | TerminalSessionError> {
	const chat = input.terminalAgentStore.getChat(input.terminalId);
	const chatSessionId = chat?.chatSessionId;
	if (!chat || !chatSessionId) return sendAgentMessage(input);

	if (chat.workspaceId !== input.workspaceId) {
		return {
			kind: "SESSION_WRONG_WORKSPACE",
			error: "Agent does not belong to this workspace",
		};
	}
	if (input.expectedAgent && !matchesAgentBinding(chat, input.expectedAgent)) {
		return {
			kind: "SESSION_NOT_ACTIVE",
			error: "The chat's agent changed before delivery",
		};
	}
	if (!input.submit || input.text.trim() === "") {
		return {
			kind: "CHAT_NEEDS_SUBMITTED_TEXT",
			error: "A chat takes a message to send, not text to leave in its input",
		};
	}
	if (!rustChats || !isRustSession(chatSessionId)) {
		return {
			kind: "SESSION_NOT_ACTIVE",
			error: "This chat is stopped. Resume it before sending a message",
		};
	}
	const signal = input.signal ?? new AbortController().signal;
	try {
		if (signal.aborted) throw new Error("Delivery was cancelled");
		const delivery = await (input.acquireDelivery?.() ?? {
			isValid: () => true,
		});
		if (!delivery?.isValid()) throw new Error("Delivery ownership changed");
		await rustChats.send(
			{
				workspaceId: input.workspaceId,
				sessionId: chatSessionId,
				prompt: input.text,
			},
			signal,
		);
	} catch (error) {
		return {
			kind: "SESSION_NOT_ACTIVE",
			error: error instanceof Error ? error.message : String(error),
		};
	}
	return { success: true };
}
