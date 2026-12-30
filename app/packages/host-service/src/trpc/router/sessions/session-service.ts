import { isRustSession } from "@organon/chat/core";
import { TRPCError } from "@trpc/server";
import { and, eq, isNull } from "drizzle-orm";
import { z } from "zod";
import { workspaces } from "../../../db/schema";
import { resolveHostAgentConfig } from "../../../terminal-agents/agent-config";
import type { HostServiceContext } from "../../../types";
import { chatContinuationTarget, chatLaunchTarget } from "../agents/agents";
import { seedDefaultsLocked } from "../settings/agent-configs";
import { seedAgentFolderTrust } from "../workspace-creation/shared/seed-agent-trust";
import { createChatSession } from "./create-chat-session";

export const createChatSessionSchema = z
	.object({
		workspaceId: z.string().uuid(),
		agent: z.string().min(1),
		prompt: z.string().default(""),
		model: z.string().min(1).optional(),
		effort: z.string().min(1).optional(),
		mode: z.string().min(1).optional(),
		resumeSessionId: z.string().min(1).optional(),
		continueSessionId: z.string().min(1).optional(),
		attachmentIds: z.array(z.string().uuid()).optional(),
		commandId: z.string().uuid().optional(),
	})
	.strict()
	.refine((input) => !(input.resumeSessionId && input.continueSessionId), {
		message: "Choose resumeSessionId or continueSessionId, not both",
	});
export type CreateChatSessionInput = z.input<typeof createChatSessionSchema>;
export type ChatSessionResult = {
	kind: "chat";
	sessionId: string;
	terminalId: string;
	label: string;
};
type SessionContext = Pick<
	HostServiceContext,
	"db" | "runtime" | "terminalAgentStore"
>;

export function requireSessionWorkspace(
	ctx: Pick<HostServiceContext, "db">,
	workspaceId: string,
) {
	const workspace = ctx.db.query.workspaces
		.findFirst({
			where: and(eq(workspaces.id, workspaceId), isNull(workspaces.archivedAt)),
		})
		.sync();
	if (!workspace)
		throw new TRPCError({
			code: "NOT_FOUND",
			message: `Workspace ${workspaceId} not found on this host — it may have been deleted.`,
		});
	return workspace;
}

/** The terminal of a chat whose agent runs in the Rust host; `null` when it stopped. */
export function runningTerminal(
	ctx: Pick<HostServiceContext, "terminalAgentStore">,
	sessionId: string,
): string | null {
	return isRustSession(sessionId)
		? (ctx.terminalAgentStore.terminalOfChat(sessionId) ?? null)
		: null;
}

/** The Rust host answers every chat it runs: one that reaches this host is gone. */
export function refuseNodeChat(
	ctx: Pick<HostServiceContext, "db">,
	workspaceId: string,
): never {
	requireSessionWorkspace(ctx, workspaceId);
	throw new TRPCError({
		code: "PRECONDITION_FAILED",
		message:
			"ACP chat sessions are not available on this host. Update host-service.",
	});
}

export async function createChatSessionInWorkspace(
	ctx: SessionContext,
	rawInput: CreateChatSessionInput,
): Promise<ChatSessionResult> {
	const input = createChatSessionSchema.parse(rawInput);
	const workspace = requireSessionWorkspace(ctx, input.workspaceId);
	seedDefaultsLocked(ctx.db);
	const target = chatLaunchTarget(ctx.db, {
		workspaceId: input.workspaceId,
		agent: input.agent,
		prompt: input.prompt,
		surface: "chat",
		model: input.model,
		attachmentIds: input.attachmentIds,
	});
	if (!target)
		throw new TRPCError({
			code: "BAD_REQUEST",
			message: `Agent ${input.agent} or its attachments cannot be used with ACP chat. No terminal was launched.`,
		});
	const commandId = input.commandId ?? crypto.randomUUID();
	const rustChats = ctx.runtime.rustChats;
	if (
		rustChats &&
		input.continueSessionId &&
		!input.model &&
		!input.effort &&
		!input.mode &&
		!input.attachmentIds?.length
	) {
		const terminalId = runningTerminal(ctx, input.continueSessionId);
		const continued = chatContinuationTarget(ctx.db, ctx.terminalAgentStore, {
			...input,
			continueTerminalId: terminalId ?? undefined,
		});
		if (terminalId && continued?.chatSessionId === input.continueSessionId) {
			const { sessionId } = await rustChats.send({
				workspaceId: input.workspaceId,
				sessionId: input.continueSessionId,
				prompt: input.prompt,
				commandId,
			});
			return { kind: "chat", sessionId, terminalId, label: target.label };
		}
	}
	if (workspace.projectId === null) {
		const config = resolveHostAgentConfig(ctx.db, input.agent);
		if (config)
			await seedAgentFolderTrust(ctx.db, workspace.worktreePath, config);
	}
	return createChatSession(rustChats, target, { ...input, commandId });
}
