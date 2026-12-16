import { randomUUID } from "node:crypto";
import { type ChatRuntime, isRustSession } from "@organon/chat-runtime";
import type { RustHostChats } from "./rustHostChats";

export async function promptChatSession({
	runtime,
	chatSessionId,
	text,
	acquireDelivery,
	signal,
	resolveCwd,
	rustChat,
}: {
	runtime: ChatRuntime;
	chatSessionId: string;
	text: string;
	acquireDelivery: () => Promise<{ isValid: () => boolean } | null>;
	signal: AbortSignal;
	/** The chat's folder, to start an agent that was stopped while unwatched. */
	resolveCwd?: (workspaceId: string) => string;
	/** Where the chat lives when the Rust host runs it. */
	rustChat?: {
		chats: RustHostChats;
		workspaceId: string;
		terminalId: string;
	};
}): Promise<void> {
	if (signal.aborted) throw new Error("Delivery was cancelled");
	const assertRunning = () => {
		if (runtime.live.get(chatSessionId)?.state.status === "dead") {
			throw new Error("The chat's agent is no longer running");
		}
	};
	assertRunning();
	const delivery = await acquireDelivery();
	if (!delivery?.isValid()) throw new Error("Delivery ownership changed");
	if (rustChat && isRustSession(chatSessionId)) {
		const { chats, workspaceId, terminalId } = rustChat;
		await chats.send(
			{ workspaceId, sessionId: chatSessionId, terminalId, prompt: text },
			signal,
		);
		return;
	}
	assertRunning();
	startStoppedAgent(runtime, chatSessionId, resolveCwd);
	runtime.commands.prompt({
		commandId: randomUUID(),
		sessionId: chatSessionId,
		clientId: randomUUID(),
		content: [{ type: "text", text }],
	});
}

/**
 * An open chat whose agent was stopped (no pane showed it for a while) gets it
 * back, resuming the same agent session; the prompt waits for it to start.
 * A closed chat stays closed.
 */
function startStoppedAgent(
	runtime: ChatRuntime,
	chatSessionId: string,
	resolveCwd: ((workspaceId: string) => string) | undefined,
): void {
	if (!resolveCwd || runtime.live.get(chatSessionId)) return;
	const session = runtime.sessions.get(chatSessionId);
	if (!session?.harnessSessionId || session.closedAt) return;
	runtime.commands.continueSession({
		sessionId: chatSessionId,
		harnessSessionId: session.harnessSessionId,
		cwd: resolveCwd(session.scopeId),
	});
}
