import {
	flattenProjectFolders,
	groupProjectsIntoFolders,
	type ProjectFolderSetting,
} from "renderer/routes/_authenticated/_dashboard/components/DashboardSidebar/utils/groupProjectsIntoFolders";

export interface ProjectOptionGroup<P> {
	key: string;
	/** The folder's path of labels, as in the sidebar; null for projects with no folder. */
	heading: string | null;
	projects: P[];
}

const byName = <P extends { name: string }>(a: P, b: P) =>
	a.name.localeCompare(b.name, undefined, { sensitivity: "base" });

/** Project options grouped by the sidebar's folder tree (D-40), names sorted inside a group. */
export function groupProjectOptions<P extends { id: string; name: string }>(
	projects: readonly P[],
	repoPathOf: (project: P) => string | null | undefined,
	folders: {
		assignments?: Record<string, string>;
		settings?: Record<string, ProjectFolderSetting>;
	} = {},
): ProjectOptionGroup<P>[] {
	const entries = projects.map((option) => ({
		id: option.id,
		repoPath: repoPathOf(option),
		option,
	}));
	const tree = groupProjectsIntoFolders(entries, folders);
	const groups: ProjectOptionGroup<P>[] = flattenProjectFolders(tree.folders)
		.filter(({ folder }) => folder.projects.length > 0)
		.map(({ folder, path }) => ({
			key: folder.key,
			heading: path.join(" / "),
			projects: folder.projects.map((entry) => entry.option).sort(byName),
		}));
	if (tree.ungrouped.length > 0) {
		groups.push({
			key: "ungrouped",
			heading: null,
			projects: tree.ungrouped.map((entry) => entry.option).sort(byName),
		});
	}
	return groups;
}

/**
 * The cmdk value of a project item: its folder heading and name. It is unique
 * where names repeat across folders, and makes the folder searchable.
 */
export function projectOptionValue(
	group: { heading: string | null },
	project: { name: string },
): string {
	return group.heading ? `${group.heading} ${project.name}` : project.name;
}
