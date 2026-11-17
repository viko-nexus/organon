export interface ProjectFolderSetting {
	folderKey: string;
	displayName: string | null;
	isCollapsed: boolean;
}

export interface ProjectFolder<P> {
	/** The folder's path on disk; also its identity. */
	key: string;
	label: string;
	isCollapsed: boolean;
	projects: P[];
}

/** The directory that holds the repository, with `/` separators. */
export function folderKeyForRepoPath(
	repoPath: string | null | undefined,
): string | null {
	if (!repoPath) return null;
	const normalized = repoPath.replaceAll("\\", "/").replace(/\/+$/, "");
	const slash = normalized.lastIndexOf("/");
	if (slash < 0) return null;
	return slash === 0 ? "/" : normalized.slice(0, slash);
}

export function folderLabel(key: string, displayName?: string | null): string {
	const name = displayName?.trim();
	if (name) return name;
	const slash = key.lastIndexOf("/");
	return slash < 0 || slash === key.length - 1 ? key : key.slice(slash + 1);
}

/**
 * Groups projects by the folder that holds their repository (decision D-16).
 * A project moved by hand goes to its assigned folder. Folders sort by label;
 * projects keep the order they were given. Projects with no path stay ungrouped.
 */
export function groupProjectsIntoFolders<
	P extends { id: string; repoPath?: string | null },
>(
	projects: readonly P[],
	options: {
		assignments?: Record<string, string>;
		settings?: Record<string, ProjectFolderSetting>;
	} = {},
): { folders: ProjectFolder<P>[]; ungrouped: P[] } {
	const assignments = options.assignments ?? {};
	const settings = options.settings ?? {};
	const byKey = new Map<string, ProjectFolder<P>>();
	const ungrouped: P[] = [];
	for (const project of projects) {
		const key =
			assignments[project.id] ?? folderKeyForRepoPath(project.repoPath);
		if (!key) {
			ungrouped.push(project);
			continue;
		}
		let folder = byKey.get(key);
		if (!folder) {
			const setting = settings[key];
			folder = {
				key,
				label: folderLabel(key, setting?.displayName),
				isCollapsed: setting?.isCollapsed ?? false,
				projects: [],
			};
			byKey.set(key, folder);
		}
		folder.projects.push(project);
	}
	const folders = [...byKey.values()].sort(
		(a, b) =>
			a.label.localeCompare(b.label, undefined, { sensitivity: "base" }) ||
			a.key.localeCompare(b.key),
	);
	return { folders, ungrouped };
}
