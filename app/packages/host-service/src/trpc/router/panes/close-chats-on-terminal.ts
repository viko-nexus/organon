import { isRustSession } from "@organon/chat/core";
import type { HostServiceContext } from "../../../types";

/** Stops the Rust host's chat the closed pane showed. */
export async function closeChatsOnTerminal(
	ctx: Pick<HostServiceContext, "runtime" | "terminalAgentStore">,
	workspaceId: string,
	terminalId: string,
): Promise<void> {
	const bound = ctx.terminalAgentStore.getChat(terminalId);
	if (
		bound?.chatSessionId &&
		bound.workspaceId === workspaceId &&
		isRustSession(bound.chatSessionId)
	)
		await ctx.runtime.rustChats?.close({
			sessionId: bound.chatSessionId,
			userClosed: true,
		});
}
