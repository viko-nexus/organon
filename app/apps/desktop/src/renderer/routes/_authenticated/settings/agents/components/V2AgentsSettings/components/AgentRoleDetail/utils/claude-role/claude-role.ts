export const SKILL_NAME = /^[A-Za-z0-9][A-Za-z0-9._:-]*$/;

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
