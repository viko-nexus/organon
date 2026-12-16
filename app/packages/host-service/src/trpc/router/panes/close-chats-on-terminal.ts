import { isRustSession } from "@organon/chat-runtime";
import type { HostServiceContext } from "../../../types";

/** A chat with no terminal of its own is shown under its session id, as `newTab` does. */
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
	const chat = ctx.runtime.chat?.();
	if (!chat) return;
	const onTerminal = chat.commands
		.listSessions({ scopeId: workspaceId, limit: 200 })
		.filter(
			(session) =>
				session.live &&
				(session.terminalId ?? session.sessionId) === terminalId,
		);
	await Promise.all(
		onTerminal.map((session) =>
			chat.commands.closeSession({
				sessionId: session.sessionId,
				userClosed: true,
			}),
		),
	);
}
