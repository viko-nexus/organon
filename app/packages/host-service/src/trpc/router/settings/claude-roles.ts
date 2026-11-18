import { TRPCError } from "@trpc/server";
import { z } from "zod";
import {
	CLAUDE_ROLE_MEMORY_SCOPES,
	type ClaudeRoleState,
	type ClaudeSkill,
	claudeConfigDir,
	listClaudeSkills,
	ROLE_NAME_PATTERN,
	readClaudeRole,
	resetClaudeRole,
	SKILL_NAME_PATTERN,
	saveClaudeRole,
} from "../../../terminal-agents/claude-roles";
import { protectedProcedure, router } from "../../index";

export type { ClaudeRoleState, ClaudeSkill };

const nameSchema = z.string().regex(ROLE_NAME_PATTERN);

/**
 * Claude Code role agents (`~/.claude/agents/<name>.md`) that Organon's
 * roles launch with `--agent <name>`: persona, skills and memory.
 */
export const claudeRolesRouter = router({
	get: protectedProcedure
		.input(z.object({ name: nameSchema }))
		.query(({ input }) => readClaudeRole(claudeConfigDir(), input.name)),

	save: protectedProcedure
		.input(
			z.object({
				name: nameSchema,
				persona: z.string().max(200_000),
				skills: z.array(z.string().regex(SKILL_NAME_PATTERN)).max(32),
				memory: z.enum(CLAUDE_ROLE_MEMORY_SCOPES).nullable(),
			}),
		)
		.mutation(({ input }) => {
			const { name, ...fields } = input;
			return saveClaudeRole(claudeConfigDir(), name, {
				...fields,
				skills: [...new Set(fields.skills)],
			});
		}),

	reset: protectedProcedure
		.input(z.object({ name: nameSchema }))
		.mutation(async ({ input }) => {
			const current = await readClaudeRole(claudeConfigDir(), input.name);
			if (!current.hasDefault) {
				throw new TRPCError({
					code: "BAD_REQUEST",
					message: `Role ${input.name} has no default`,
				});
			}
			return resetClaudeRole(claudeConfigDir(), input.name);
		}),

	skills: protectedProcedure.query(() => listClaudeSkills(claudeConfigDir())),
});
