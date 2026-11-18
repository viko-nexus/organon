import type { HostAgentConfig } from "@organon/host-service/settings";

const ROLE_NAME = /^[a-z0-9][a-z0-9_-]*$/;
export const SKILL_NAME = /^[A-Za-z0-9][A-Za-z0-9._:-]*$/;

/** The Claude Code agent a Claude role launches with `--agent <name>`. */
export function claudeRoleAgentName(
	config: Pick<HostAgentConfig, "presetId" | "roleArgs">,
): string | null {
	if (config.presetId !== "claude") return null;
	const args = config.roleArgs;
	for (let index = 0; index < args.length; index++) {
		const arg = args[index] ?? "";
		let value: string | undefined;
		if (arg === "--agent") value = args[index + 1];
		else if (arg.startsWith("--agent=")) value = arg.slice("--agent=".length);
		else continue;
		return value !== undefined && ROLE_NAME.test(value) ? value : null;
	}
	return null;
}

export interface SkillRow {
	name: string;
	checked: boolean;
}

/** Selected skills first in their order, then the other installed ones. */
export function skillRows(
	installed: ReadonlyArray<{ name: string }>,
	selected: readonly string[],
	filter: string,
): SkillRow[] {
	const chosen = new Set(selected);
	const rows: SkillRow[] = [
		...selected.map((name) => ({ name, checked: true })),
		...installed
			.filter((skill) => !chosen.has(skill.name))
			.map((skill) => ({ name: skill.name, checked: false })),
	];
	const needle = filter.trim().toLowerCase();
	return needle
		? rows.filter((row) => row.name.toLowerCase().includes(needle))
		: rows;
}
