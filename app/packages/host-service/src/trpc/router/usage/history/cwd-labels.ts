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
 * whose name another project also uses carries its project's name.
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
	const groupsByLabel = new Map<string, Set<string | null>>();
	for (const { label, group } of [...projectLabels, ...workspaceLabels]) {
		const groups = groupsByLabel.get(label) ?? new Set();
		groups.add(group ?? null);
		groupsByLabel.set(label, groups);
	}
	return [
		...workspaceLabels.map((entry) =>
			entry.kind === "workspace" &&
			entry.group &&
			(groupsByLabel.get(entry.label)?.size ?? 0) > 1
				? { ...entry, label: `${entry.label} · ${entry.group}` }
				: entry,
		),
		...projectLabels,
	];
}
