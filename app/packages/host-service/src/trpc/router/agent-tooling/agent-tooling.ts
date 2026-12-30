import { homedir } from "node:os";
import { join } from "node:path";
import type { McpServerEntry } from "@organon/shared/mcp-servers";
import { TRPCError } from "@trpc/server";
import { eq } from "drizzle-orm";
import { z } from "zod";
import { buildChatAgentEnv } from "../../../chat-agents/agentEnv";
import { workspaces } from "../../../db/schema";
import { resolveHostAgentConfig } from "../../../terminal-agents/agent-config";
import type { HostServiceContext } from "../../../types";
import { queryProcedure, router } from "../../index";
import { isMcpServerAgent, listMcpServers } from "./mcp-servers";

// Declaration emit (docs/interim-router-types.md): the procedure's return
// type must be nameable from dist-types, and shared is runtime-neutral so
// mobile can resolve it.
export type { McpServerEntry } from "@organon/shared/mcp-servers";

function findWorkspace(ctx: HostServiceContext, workspaceId: string) {
	const workspace = ctx.db.query.workspaces
		.findFirst({ where: eq(workspaces.id, workspaceId) })
		.sync();
	if (!workspace) {
		throw new TRPCError({
			code: "NOT_FOUND",
			message: `Workspace ${workspaceId} not found on this host`,
		});
	}
	return workspace;
}

export const agentToolingRouter = router({
	listMcpServers: queryProcedure
		.input(
			z.object({
				workspaceId: z.string(),
				agent: z.string(),
				refresh: z.boolean().optional(),
			}),
		)
		.query(
			async ({
				ctx,
				input,
			}): Promise<{ servers: McpServerEntry[]; supported: boolean }> => {
				const workspace = findWorkspace(ctx, input.workspaceId);
				const config = resolveHostAgentConfig(ctx.db, input.agent);
				const presetId = config?.presetId ?? input.agent;
				if (!isMcpServerAgent(presetId))
					return { servers: [], supported: false };
				const home = homedir();
				const env = await buildChatAgentEnv({
					db: ctx.db,
					cwd: workspace.worktreePath,
					workspaceId: input.workspaceId,
				});
				const claudeDir = env.CLAUDE_CONFIG_DIR?.trim();
				const codexHome = env.CODEX_HOME?.trim();
				const servers = await listMcpServers({
					worktreePath: workspace.worktreePath,
					agent: presetId,
					refresh: input.refresh,
					paths: {
						homeDir: home,
						claudeStatePath: claudeDir
							? join(claudeDir, ".claude.json")
							: join(home, ".claude.json"),
						codexConfigPath: join(
							codexHome || join(home, ".codex"),
							"config.toml",
						),
					},
				});
				return { servers, supported: true };
			},
		),
});
