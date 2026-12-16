import { eq } from "drizzle-orm";
import { z } from "zod";
import type { HostDb } from "../db";
import { agentProfiles } from "../db/schema";

const rulesSchema = z.object({
	ask: z.array(z.string()),
	deny: z.array(z.string()),
});

const storedSchema = z.object({
	instructions: z.string().default(""),
	rules: rulesSchema.nullable().default(null),
});

export type AgentRules = z.infer<typeof rulesSchema>;
export type AgentBriefing = { instructions: string; rules: AgentRules | null };

/** How an agent's rules bind a chat: Claude keeps them, others start in this mode, which asks. */
const ASKING_MODE: Record<string, string> = {
	"codex-acp": "read-only",
	"agy-acp": "default",
};

/**
 * The instructions and rules of the agent a chat runs as (`agent_profiles.rs` `briefing`).
 * Throws for an agent that cannot be read: its chat must not start without its rules.
 */
export function agentBriefing(
	db: HostDb,
	id: string | undefined,
): AgentBriefing {
	const row = id
		? db
				.select({ json: agentProfiles.agentJson })
				.from(agentProfiles)
				.where(eq(agentProfiles.agentId, id))
				.get()
		: undefined;
	if (!row) return { instructions: "", rules: null };
	const stored = storedSchema.parse(JSON.parse(row.json));
	const { rules } = stored;
	return {
		instructions: stored.instructions.trim(),
		rules: rules && rules.ask.length + rules.deny.length > 0 ? rules : null,
	};
}

/** The start mode an agent with rules is held to; throws on a provider that has none. */
export function askingMode(
	harness: string,
	rules: AgentRules | null,
): string | undefined {
	if (!rules || harness === "claude-acp") return undefined;
	const mode = ASKING_MODE[harness];
	if (!mode) {
		throw new Error(
			"This agent has rules, which this provider cannot keep. Run it on Claude, Codex or Antigravity.",
		);
	}
	return mode;
}

/**
 * `_meta` that gives Claude Code the rules. The `rtk` hook rewrites `gh pr merge` to
 * `rtk gh pr merge` before rules are matched, and `rtk bypass gh pr merge` runs it as it is, so
 * command rules go in those forms too.
 */
export function claudeRulesMeta(rules: AgentRules | null) {
	if (!rules) return {};
	const all = (list: string[]) =>
		list.flatMap((rule) =>
			/^Bash\([^*)]/.test(rule)
				? [
						rule,
						rule.replace("Bash(", "Bash(rtk "),
						rule.replace("Bash(", "Bash(rtk * "),
					]
				: [rule],
		);
	const permissions = { ask: all(rules.ask), deny: all(rules.deny) };
	return { claudeCode: { options: { settings: { permissions } } } };
}
