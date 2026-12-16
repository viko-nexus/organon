import type { LiveSession } from "@organon/chat-runtime";
import { z } from "zod";
import type { ClosedChat } from "./resumeAfterUpdate";

export const stoppedChatSchema = z.object({
	scopeId: z.string().min(1),
	harness: z.string().min(1),
	harnessSessionId: z.string().min(1),
	terminalId: z.string().min(1).nullish(),
});

export type StoppedChat = z.infer<typeof stoppedChatSchema>;

/**
 * Whether nothing here still needs the chat, so the Rust host may open its
 * agent session: no agent runs on it, and no cut-off turn or prompts wait for
 * an answer. An agent that is starting has no session id yet, so any in the
 * same workspace counts as one on it.
 */
export function releasesChat(
	chat: StoppedChat,
	live: readonly Pick<LiveSession, "scopeId" | "terminalId" | "state">[],
	waiting: readonly Pick<ClosedChat, "scopeId" | "harnessSessionId">[],
): boolean {
	const running = live.some(({ scopeId, terminalId, state }) => {
		if (state.status === "dead") return false;
		if (chat.terminalId && terminalId === chat.terminalId) return true;
		if (scopeId !== chat.scopeId || state.harness !== chat.harness)
			return false;
		return (
			!state.harnessSessionId ||
			state.harnessSessionId === chat.harnessSessionId
		);
	});
	return (
		!running &&
		!waiting.some(
			(closed) =>
				closed.scopeId === chat.scopeId &&
				closed.harnessSessionId === chat.harnessSessionId,
		)
	);
}
