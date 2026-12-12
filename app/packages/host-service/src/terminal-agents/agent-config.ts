import { PROVIDER_KEY_ENV } from "@organon/shared/provider-key";
import { and, asc, eq, isNull } from "drizzle-orm";
import type { HostDb } from "../db";
import { hostAgentConfigs } from "../db/schema";
import { resolveDefaultAccountEnv } from "../trpc/router/usage/default-account";
import { effectiveAgentRow } from "./agent-roles";

export interface ResolvedHostAgentConfig {
	id: string;
	presetId: string;
	label: string;
	command: string;
	args: string[];
	promptTransport: "argv" | "stdin";
	promptArgs: string[];
	resumeArgs: string[];
	forkArgs: string[];
	env: Record<string, string>;
}

function parseArgv(value: string): string[] {
	try {
		const parsed = JSON.parse(value);
		if (
			!Array.isArray(parsed) ||
			parsed.some((entry) => typeof entry !== "string")
		) {
			return [];
		}
		return parsed as string[];
	} catch {
		return [];
	}
}

function parseEnv(value: string): Record<string, string> {
	try {
		const parsed = JSON.parse(value);
		if (
			parsed === null ||
			typeof parsed !== "object" ||
			Array.isArray(parsed) ||
			Object.values(parsed).some((entry) => typeof entry !== "string")
		) {
			return {};
		}
		return parsed as Record<string, string>;
	} catch {
		return {};
	}
}

function rowToConfig(
	row: typeof hostAgentConfigs.$inferSelect,
): ResolvedHostAgentConfig {
	return {
		id: row.id,
		presetId: row.presetId,
		label: row.label,
		command: row.command,
		args: parseArgv(row.argsJson),
		promptTransport: row.promptTransport as "argv" | "stdin",
		promptArgs: parseArgv(row.promptArgsJson),
		resumeArgs: parseArgv(row.resumeArgsJson),
		forkArgs: parseArgv(row.forkArgsJson),
		env: parseEnv(row.envJson),
	};
}

/**
 * Look up a HostAgentConfig by its instance id first, then fall back to the
 * lowest-`order` row matching by presetId. Preset ids are short slugs;
 * instance ids are UUIDs — they don't collide.
 */
export function resolveHostAgentConfig(
	db: HostDb,
	agent: string,
): ResolvedHostAgentConfig | null {
	const byId = db
		.select()
		.from(hostAgentConfigs)
		.where(eq(hostAgentConfigs.id, agent))
		.get();
	if (byId) {
		// A role launches as its provider with the role's args appended.
		const parent = byId.parentId
			? db
					.select()
					.from(hostAgentConfigs)
					.where(eq(hostAgentConfigs.id, byId.parentId))
					.get()
			: undefined;
		return rowToConfig(effectiveAgentRow(byId, parent));
	}

	// A preset id names the provider, never one of its roles, and never a custom provider:
	// those share Claude's preset id, and only their own id may send work to their endpoint.
	const byPreset = db
		.select()
		.from(hostAgentConfigs)
		.where(
			and(
				eq(hostAgentConfigs.presetId, agent),
				isNull(hostAgentConfigs.parentId),
			),
		)
		.orderBy(asc(hostAgentConfigs.displayOrder))
		.all()
		.map(rowToConfig)
		.find((config) => !config.env[PROVIDER_KEY_ENV]);
	if (byPreset) return byPreset;

	return null;
}

/**
 * The account env an agent config launches under. The Usage tab's default
 * account supplies `CLAUDE_CONFIG_DIR` / `CODEX_HOME`, and per-agent env
 * wins, so a "Claude (work)" agent with its own config dir stays pinned.
 * Anything that reads the agent's session store must look where this points.
 */
export function agentLaunchEnv(
	db: HostDb,
	config: Pick<ResolvedHostAgentConfig, "presetId" | "env">,
): Record<string, string> {
	return { ...resolveDefaultAccountEnv(db, config.presetId), ...config.env };
}
