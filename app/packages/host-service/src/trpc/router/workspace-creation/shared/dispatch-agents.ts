import { z } from "zod";
import type { HostServiceContext } from "../../../../types";
import { type AgentRunResult, runAgentInWorkspace } from "../../agents";
import { startedNoChat } from "../../sessions/create-chat-session";

export const agentLaunchSchema = z
	.object({
		agent: z.string().min(1),
		prompt: z.string(),
		attachmentIds: z.array(z.string().uuid()).optional(),
		model: z.string().optional(),
		effort: z.string().optional(),
		mode: z.string().optional(),
		surface: z.enum(["terminal", "chat"]).optional(),
	})
	.refine(
		(value) =>
			value.prompt.length > 0 || (value.attachmentIds?.length ?? 0) > 0,
		{ message: "Agent launch requires a prompt or attachments" },
	);

export type AgentLaunchResult =
	| ({ ok: true } & AgentRunResult)
	/** `notStarted`: surely no agent started, so the client may start it again. */
	| { ok: false; error: string; notStarted?: true };

export function failedLaunch(err: unknown): AgentLaunchResult {
	return {
		ok: false,
		error: err instanceof Error ? err.message : String(err),
		...(startedNoChat(err) ? { notStarted: true as const } : {}),
	};
}

export async function dispatchSugarAgents(
	ctx: HostServiceContext,
	workspaceId: string,
	launches: z.infer<typeof agentLaunchSchema>[],
): Promise<AgentLaunchResult[]> {
	if (launches.length === 0) return [];
	return Promise.all(
		launches.map(async (entry) => {
			try {
				const result = await runAgentInWorkspace(ctx, {
					workspaceId,
					agent: entry.agent,
					prompt: entry.prompt,
					attachmentIds: entry.attachmentIds,
					model: entry.model,
					effort: entry.effort,
					mode: entry.mode,
					surface: entry.surface,
				});
				return { ok: true as const, ...result };
			} catch (err) {
				return failedLaunch(err);
			}
		}),
	);
}
