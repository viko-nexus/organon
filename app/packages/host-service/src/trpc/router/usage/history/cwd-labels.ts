import { basename } from "node:path";
import type { CwdLabel } from "./aggregate";

export interface LabelWorkspaceRow {
	worktreePath: string | null;
	name: string | null;
	type: string;
	projectId: string | null;
}

export interface LabelProjectRow {
	id: string;
	repoPath: string | null;
	name: string | null;
}

/**
 * Labels that attribute transcript cwds to workspaces and projects. Usage
 * rows are keyed by label, so each label names one place: a project's main
 * folder counts as its project (every one is named "local"), and a workspace
 * whose name is taken elsewhere carries its project's name, or its folder's
 * name when the other place is in the same project.
 */
export function buildCwdLabels(
	workspaceRows: LabelWorkspaceRow[],
	projectRows: LabelProjectRow[],
): CwdLabel[] {
	const projectNameById = new Map(
		projectRows.map((row) => [
			row.id,
			row.name || basename(row.repoPath ?? ""),
		]),
	);
	const projectLabels = projectRows.flatMap((row): CwdLabel[] => {
		if (!row.repoPath) return [];
		const label = row.name || basename(row.repoPath);
		return [{ prefix: row.repoPath, label, kind: "project", group: label }];
	});
	const workspaceLabels = workspaceRows.flatMap((row): CwdLabel[] => {
		if (!row.worktreePath) return [];
		const group = row.projectId
			? (projectNameById.get(row.projectId) ?? null)
			: null;
		if (row.type === "local" && group) {
			return [
				{ prefix: row.worktreePath, label: group, kind: "project", group },
			];
		}
		return [
			{
				prefix: row.worktreePath,
				label: row.name || basename(row.worktreePath),
				kind: "workspace",
				group,
			},
		];
	});
	const all = [...projectLabels, ...workspaceLabels];
	return [
		...workspaceLabels.map((entry) => {
			if (entry.kind !== "workspace") return entry;
			const others = all.filter(
				(other) => other.label === entry.label && other.prefix !== entry.prefix,
			);
			if (others.length === 0) return entry;
			const group = entry.group ?? null;
			const suffix =
				group && others.every((other) => (other.group ?? null) !== group)
					? group
					: basename(entry.prefix);
			return { ...entry, label: `${entry.label} · ${suffix}` };
		}),
		...projectLabels,
	];
}
