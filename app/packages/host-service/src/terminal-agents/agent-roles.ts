import type { hostAgentConfigs } from "../db/schema";

type AgentConfigRow = typeof hostAgentConfigs.$inferSelect;

/** The columns a role reads; enough for both the settings API and launches. */
export type RoleRowLike = Pick<
	AgentConfigRow,
	| "id"
	| "presetId"
	| "iconId"
	| "label"
	| "command"
	| "argsJson"
	| "promptTransport"
	| "promptArgsJson"
	| "resumeArgsJson"
	| "forkArgsJson"
	| "envJson"
	| "displayOrder"
	| "parentId"
>;

function parseJson<T>(
	value: string,
	fallback: T,
	isValid: (v: unknown) => boolean,
): T {
	try {
		const parsed: unknown = JSON.parse(value);
		return isValid(parsed) ? (parsed as T) : fallback;
	} catch {
		return fallback;
	}
}

export function parseArgvJson(value: string): string[] {
	return parseJson<string[]>(
		value,
		[],
		(v) => Array.isArray(v) && v.every((item) => typeof item === "string"),
	);
}

export function parseEnvJson(value: string): Record<string, string> {
	return parseJson<Record<string, string>>(
		value,
		{},
		(v) =>
			v !== null &&
			typeof v === "object" &&
			!Array.isArray(v) &&
			Object.values(v).every((item) => typeof item === "string"),
	);
}

/**
 * The row a role actually launches with: the provider's command, transport,
 * prompt/resume/fork args and preset, followed by the role's own args and
 * env. A row without a parent, or whose parent is gone, is returned as is.
 */
export function effectiveAgentRow<T extends RoleRowLike>(
	row: T,
	parent: RoleRowLike | undefined,
): T {
	if (!row.parentId || !parent) return row;
	return {
		...row,
		presetId: parent.presetId,
		iconId: row.iconId ?? parent.iconId,
		command: parent.command,
		argsJson: JSON.stringify([
			...parseArgvJson(parent.argsJson),
			...parseArgvJson(row.argsJson),
		]),
		promptTransport: parent.promptTransport,
		promptArgsJson: parent.promptArgsJson,
		resumeArgsJson: parent.resumeArgsJson,
		forkArgsJson: parent.forkArgsJson,
		envJson: JSON.stringify({
			...parseEnvJson(parent.envJson),
			...parseEnvJson(row.envJson),
		}),
	};
}

/** The args a role adds after its provider's own. */
export function roleOwnArgs(
	rowArgs: readonly string[],
	parentArgs: readonly string[],
): string[] {
	const startsWithParent =
		parentArgs.length > 0 &&
		parentArgs.every((arg, index) => rowArgs[index] === arg);
	return startsWithParent ? rowArgs.slice(parentArgs.length) : [...rowArgs];
}

/**
 * Rows added before roles existed ran a provider's command with `--agent`
 * as a standalone custom agent. Returns, for each such row, the provider it
 * belongs to and the args it keeps: the provider is the lowest-ordered
 * built-in row with the same command, and the provider's own args are
 * dropped from the front.
 */
export function planLegacyRoleAdoption(
	rows: readonly RoleRowLike[],
): Array<{ id: string; parentId: string; presetId: string; args: string[] }> {
	const providers = rows
		.filter((row) => !row.parentId && row.presetId !== "custom")
		.sort((a, b) => a.displayOrder - b.displayOrder);
	const plans: Array<{
		id: string;
		parentId: string;
		presetId: string;
		args: string[];
	}> = [];
	for (const row of rows) {
		if (row.parentId || row.presetId !== "custom") continue;
		const args = parseArgvJson(row.argsJson);
		if (!args.some((arg) => arg === "--agent" || arg.startsWith("--agent="))) {
			continue;
		}
		const provider = providers.find((p) => p.command === row.command);
		if (!provider) continue;
		plans.push({
			id: row.id,
			parentId: provider.id,
			presetId: provider.presetId,
			args: roleOwnArgs(args, parseArgvJson(provider.argsJson)),
		});
	}
	return plans;
}
