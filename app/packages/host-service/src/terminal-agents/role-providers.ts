import { join } from "node:path";
import type { hostAgentConfigs } from "../db/schema";
import { parseArgvJson } from "./agent-roles";

type AgentConfigRow = typeof hostAgentConfigs.$inferSelect;

/**
 * Providers that can run an agent with its persona, skills, memory and
 * permission rules. Others stay off until their launcher is proven, so a
 * gated agent (Deployer) never runs without its gate.
 */
export const ROLE_SUPPORTED_PRESET_IDS: readonly string[] = ["claude"];

export function supportsRoles(presetId: string): boolean {
	return ROLE_SUPPORTED_PRESET_IDS.includes(presetId);
}

/** Args a provider's role row adds after the provider's own; null when the
 * provider cannot run agents. */
export function roleLaunchArgs(
	presetId: string,
	key: string,
	claudeConfigDir: string,
): string[] | null {
	if (presetId !== "claude") return null;
	return [
		"--agent",
		key,
		"--settings",
		join(claudeConfigDir, "roles", `${key}.settings.json`),
	];
}

/** A lowercase agent name usable as a file name: `Business Analyst` → `business-analyst`. */
export function slugifyRoleKey(label: string): string {
	const slug = label
		.toLowerCase()
		.replace(/[^a-z0-9]+/g, "-")
		.replace(/^-+|-+$/g, "");
	return slug || "agent";
}

export function uniqueRoleKey(
	base: string,
	taken: ReadonlySet<string>,
): string {
	if (!taken.has(base)) return base;
	for (let suffix = 2; ; suffix++) {
		const candidate = `${base}-${suffix}`;
		if (!taken.has(candidate)) return candidate;
	}
}

function claudeAgentName(args: readonly string[]): string | null {
	const index = args.indexOf("--agent");
	if (index >= 0) return args[index + 1] ?? null;
	const inline = args.find((arg) => arg.startsWith("--agent="));
	return inline ? inline.slice("--agent=".length) : null;
}

export interface RoleKeyAdoption {
	id: string;
	key: string;
	label: string;
}

/**
 * Role rows made before agents existed get an agent: the Claude `--agent`
 * name when there is one, otherwise their label as a slug.
 */
export function planRoleKeyAdoption(
	rows: ReadonlyArray<
		Pick<
			AgentConfigRow,
			"id" | "parentId" | "roleKey" | "label" | "argsJson" | "presetId"
		>
	>,
): RoleKeyAdoption[] {
	const plans: RoleKeyAdoption[] = [];
	for (const row of rows) {
		if (!row.parentId || row.roleKey) continue;
		const agentName =
			row.presetId === "claude"
				? claudeAgentName(parseArgvJson(row.argsJson))
				: null;
		const key =
			agentName && /^[a-z0-9][a-z0-9_-]*$/.test(agentName)
				? agentName
				: slugifyRoleKey(row.label);
		plans.push({ id: row.id, key, label: row.label });
	}
	return plans;
}
