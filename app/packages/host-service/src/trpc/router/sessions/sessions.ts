import type {
	ChatSession,
	ChatSessionListEntry,
	GetSessionResult,
	PageResult,
	PromptResult,
} from "@organon/chat/client";
import { cursorSchema } from "@organon/chat/protocol";
import { TRPCError } from "@trpc/server";
import { z } from "zod";
import { installedChatPresets } from "../../../chat-agents/installedChatAgents";
import {
	getTerminalBaseEnv,
	waitForTerminalBaseEnv,
} from "../../../terminal/env";
import { protectedProcedure, queryProcedure, router } from "../../index";
import { chatLaunchTarget } from "../agents/agents";
import { seedDefaultsLocked } from "../settings/agent-configs";
import {
	type ChatSessionResult,
	createChatSessionInWorkspace,
	createChatSessionSchema,
	refuseNodeChat,
	requireSessionWorkspace,
} from "./session-service";

const sessionInput = z.object({
	workspaceId: z.string().uuid(),
	sessionId: z.string().min(1),
});

// The Rust host in front answers `list`, `get`, `read`, `send` and `resume` for every chat it
// runs; what it hands on here names a chat no agent runs. The output types are kept for the CLI.
export const sessionsRouter = router({
	closedMidTurn: queryProcedure.query(
		async ({ ctx }) =>
			(await ctx.runtime.rustChats?.cutOff().catch((error: unknown) => {
				console.warn("[sessions] the Rust host's cut-off chats:", error);
				return [];
			})) ?? [],
	),
	resumeClosedMidTurn: protectedProcedure.mutation(async ({ ctx }) => ({
		resumed: (await ctx.runtime.rustChats?.resumeCutOff()) ?? 0,
	})),
	keepClosedMidTurnPaused: protectedProcedure.mutation(async ({ ctx }) => {
		await ctx.runtime.rustChats?.keepCutOffPaused();
		return { ok: true };
	}),
	capabilities: protectedProcedure
		.input(z.object({ agent: z.string().min(1) }))
		.query(({ ctx, input }) => {
			seedDefaultsLocked(ctx.db);
			const target = chatLaunchTarget(ctx.db, {
				workspaceId: "",
				agent: input.agent,
				prompt: "",
				surface: "chat",
			});
			return { supported: !!target && !!ctx.runtime.rustChats };
		}),
	installedAgents: protectedProcedure.query(async () => {
		await waitForTerminalBaseEnv();
		return { presetIds: installedChatPresets(getTerminalBaseEnv()) };
	}),
	create: protectedProcedure
		.input(createChatSessionSchema)
		.mutation(({ ctx, input }) => createChatSessionInWorkspace(ctx, input)),
	list: protectedProcedure
		.input(
			z.object({
				workspaceId: z.string().uuid(),
				limit: z.number().int().positive().max(200).default(50),
			}),
		)
		.query(({ ctx, input }): ChatSessionListEntry[] =>
			refuseNodeChat(ctx, input.workspaceId),
		),
	get: protectedProcedure
		.input(sessionInput)
		.query(({ ctx, input }): GetSessionResult & { session: ChatSession } =>
			refuseNodeChat(ctx, input.workspaceId),
		),
	read: protectedProcedure
		.input(
			sessionInput.extend({
				limit: z.number().int().positive().max(500).default(200),
				before: cursorSchema.optional(),
			}),
		)
		.query(
			({ ctx, input }): PageResult => refuseNodeChat(ctx, input.workspaceId),
		),
	send: protectedProcedure
		.input(
			sessionInput.extend({
				prompt: z.string().min(1),
				commandId: z.string().uuid().optional(),
			}),
		)
		.mutation(({ ctx, input }): PromptResult => {
			requireSessionWorkspace(ctx, input.workspaceId);
			throw new TRPCError({
				code: "CONFLICT",
				message:
					"This chat session is stopped. Resume it before sending a prompt.",
			});
		}),
	close: protectedProcedure
		.input(sessionInput)
		.mutation(async ({ ctx, input }): Promise<void> => {
			const rustChats = ctx.runtime.rustChats;
			if (!rustChats) refuseNodeChat(ctx, input.workspaceId);
			requireSessionWorkspace(ctx, input.workspaceId);
			await rustChats.close({ sessionId: input.sessionId, userClosed: true });
		}),
	resume: protectedProcedure
		.input(sessionInput.extend({ commandId: z.string().uuid().optional() }))
		.mutation(({ ctx, input }): ChatSessionResult & { notice?: string } =>
			refuseNodeChat(ctx, input.workspaceId),
		),
});
