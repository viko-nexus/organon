import { presetForAcpHarness } from "@organon/chat/core";
import { cursorSchema } from "@organon/chat/protocol";
import { TRPCError } from "@trpc/server";
import { z } from "zod";
import { installedChatPresets } from "../../../chat-agents/installedChatAgents";
import {
	getTerminalBaseEnv,
	waitForTerminalBaseEnv,
} from "../../../terminal/env";
import { protectedProcedure, queryProcedure, router } from "../../index";
import { chatLaunchTarget, storedChatConfig } from "../agents/agents";
import { seedDefaultsLocked } from "../settings/agent-configs";
import {
	createChatSessionInWorkspace,
	createChatSessionSchema,
	requireChatRuntime,
	requireChatSession,
	requireSessionWorkspace,
	runningTerminal,
	runsInRust,
} from "./session-service";
import { sessionsClientId } from "./utils/sessionsClientId";

const sessionInput = z.object({
	workspaceId: z.string().uuid(),
	sessionId: z.string().min(1),
});

export const sessionsRouter = router({
	closedMidTurn: queryProcedure.query(async ({ ctx }) => {
		const rustChats = await ctx.runtime.rustChats
			?.cutOff()
			.catch((error: unknown) => {
				console.warn("[sessions] the Rust host's cut-off chats:", error);
				return [];
			});
		return [...(ctx.runtime.closedMidTurn?.list() ?? []), ...(rustChats ?? [])];
	}),
	resumeClosedMidTurn: protectedProcedure.mutation(async ({ ctx }) => {
		const here = (await ctx.runtime.closedMidTurn?.resume()) ?? 0;
		const there = (await ctx.runtime.rustChats?.resumeCutOff()) ?? 0;
		return { resumed: here + there };
	}),
	keepClosedMidTurnPaused: protectedProcedure.mutation(async ({ ctx }) => {
		ctx.runtime.closedMidTurn?.keepPaused();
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
			return {
				supported:
					!!target && !!ctx.runtime.chat?.()?.live.supports(target.harness),
			};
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
		.query(({ ctx, input }) => {
			requireSessionWorkspace(ctx, input.workspaceId);
			return requireChatRuntime(ctx)
				.commands.listSessions({
					scopeId: input.workspaceId,
					limit: input.limit,
				})
				.filter((session) => presetForAcpHarness(session.harness))
				.map((session) => ({
					...session,
					live: session.live || runsInRust(ctx, session.sessionId),
				}));
		}),
	get: protectedProcedure.input(sessionInput).query(({ ctx, input }) => {
		const { chat: _chat, ...result } = requireChatSession(
			ctx,
			input.workspaceId,
			input.sessionId,
		);
		return result;
	}),
	read: protectedProcedure
		.input(
			sessionInput.extend({
				limit: z.number().int().positive().max(500).default(200),
				before: cursorSchema.optional(),
			}),
		)
		.query(({ ctx, input }) => {
			const { chat } = requireChatSession(
				ctx,
				input.workspaceId,
				input.sessionId,
			);
			return chat.commands.getItems({
				sessionId: input.sessionId,
				limit: input.limit,
				before: input.before,
			});
		}),
	send: protectedProcedure
		.input(
			sessionInput.extend({
				prompt: z.string().min(1),
				commandId: z.string().uuid().optional(),
			}),
		)
		.mutation(({ ctx, input }) => {
			const { chat, live } = requireChatSession(
				ctx,
				input.workspaceId,
				input.sessionId,
			);
			if (!live || chat.live.get(input.sessionId)?.state.status === "dead")
				throw new TRPCError({
					code: "CONFLICT",
					message:
						"This chat session is stopped. Resume it before sending a prompt.",
				});
			const commandId = input.commandId ?? crypto.randomUUID();
			return chat.commands.prompt({
				commandId,
				sessionId: input.sessionId,
				clientId: sessionsClientId(commandId),
				content: [{ type: "text", text: input.prompt }],
			});
		}),
	close: protectedProcedure.input(sessionInput).mutation(({ ctx, input }) => {
		const { chat } = requireChatSession(
			ctx,
			input.workspaceId,
			input.sessionId,
		);
		return chat.commands.closeSession({
			sessionId: input.sessionId,
			userClosed: true,
		});
	}),
	resume: protectedProcedure
		.input(sessionInput.extend({ commandId: z.string().uuid().optional() }))
		.mutation(async ({ ctx, input }) => {
			const { chat, session } = requireChatSession(
				ctx,
				input.workspaceId,
				input.sessionId,
			);
			const presetId = presetForAcpHarness(session.harness);
			if (!presetId)
				throw new TRPCError({
					code: "BAD_REQUEST",
					message: "This provider does not support ACP chat.",
				});
			const terminalId = runningTerminal(ctx, chat, session.sessionId);
			if (terminalId)
				return {
					kind: "chat" as const,
					sessionId: session.sessionId,
					terminalId,
					label: presetId,
				};
			if (!session.harnessSessionId)
				throw new TRPCError({
					code: "PRECONDITION_FAILED",
					message: "This chat has no saved provider session to resume.",
				});
			// Reopen on the agent config it ran under, so it keeps that account.
			// A config deleted or moved to another CLI since then falls back to
			// the default account, and the reply says so.
			const { stored, keeps: keepsConfig } = storedChatConfig(ctx.db, session);
			const created = await createChatSessionInWorkspace(
				ctx,
				{
					workspaceId: input.workspaceId,
					agent: keepsConfig && stored ? stored.id : presetId,
					resumeSessionId: session.harnessSessionId,
					commandId: input.commandId,
				},
				{ withoutAgentConfig: !keepsConfig },
			);
			if (!session.agentConfigId || keepsConfig) return created;
			return {
				...created,
				notice: stored
					? `Agent "${stored.label}" no longer runs this chat's CLI, so the chat resumed on the default ${presetId} account.`
					: `The agent this chat ran under was deleted, so the chat resumed on the default ${presetId} account.`,
			};
		}),
});
