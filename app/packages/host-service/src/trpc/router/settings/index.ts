import { claudeInstructionsRouter } from "../../../terminal-agents/claude-instructions";
import { router } from "../../index";
import { agentConfigsRouter } from "./agent-configs";
import { branchPrefixRouter } from "./branch-prefix";
import { chatRetentionRouter } from "./chat-retention";
import { claudeRolesRouter } from "./claude-roles";
import { rolesRouter } from "./roles";
import { worktreeLocationRouter } from "./worktree-location";

export const settingsRouter = router({
	agentConfigs: agentConfigsRouter,
	branchPrefix: branchPrefixRouter,
	chatRetention: chatRetentionRouter,
	claudeInstructions: claudeInstructionsRouter,
	claudeRoles: claudeRolesRouter,
	roles: rolesRouter,
	worktreeLocation: worktreeLocationRouter,
});

export type { HostAgentConfig } from "./agent-configs";
export type { ClaudeRoleState, ClaudeSkill } from "./claude-roles";
export type { HostRole, HostRolesList } from "./roles";
export type { HostWorktreeLocationSettings } from "./worktree-location";
