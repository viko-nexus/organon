import type { SidebarProjectSortMode } from "renderer/routes/_authenticated/providers/CollectionsProvider/dashboardSidebarLocal/schema";
import {
	groupProjectsIntoFolders,
	type ProjectFolder,
	type ProjectFolderSetting,
} from "../groupProjectsIntoFolders";
import {
	interleaveByName,
	sortProjectsByName,
} from "../sortDashboardSidebarProjects";

export interface SidebarProjectSection<P> {
	key: string;
	/** Null for projects that sit outside every folder. */
	folder: ProjectFolder<P> | null;
	/** Folder labels from the top folder down; empty outside folders. */
	path: string[];
	/** Consecutive sidebar rows directly in this folder. */
	projects: P[];
}

/**
 * The sidebar's project tree as a flat list of sections, rows in exactly the
 * sidebar's order: subfolders before a folder's projects, projects in drag
 * order; when sorted by name, folders and projects mixed A-Z at each level.
 * A folder's projects that follow its subfolders get a section of their own.
 */
export function sidebarProjectSections<
	P extends { id: string; name: string; repoPath?: string | null },
>(
	projects: readonly P[],
	options: {
		assignments?: Record<string, string>;
		settings?: Record<string, ProjectFolderSetting>;
		sortMode: SidebarProjectSortMode;
	},
): SidebarProjectSection<P>[] {
	const byName = options.sortMode === "name";
	const tree = groupProjectsIntoFolders(
		byName ? sortProjectsByName([...projects]) : projects,
		options,
	);
	type Row = { folder: ProjectFolder<P> | null; path: string[]; project: P };
	// Mirrors DashboardSidebar's folderedGroups (manual) and inNameOrder (name).
	const rowsOf = (
		folders: ProjectFolder<P>[],
		loose: P[],
		parent: ProjectFolder<P> | null,
		path: string[],
	): Row[] => {
		const folderBlocks = folders.map((folder) => {
			const own = [...path, folder.label];
			return {
				name: folder.label,
				rows: rowsOf(folder.folders, folder.projects, folder, own),
			};
		});
		const projectBlocks = loose.map((project) => ({
			name: project.name,
			rows: [{ folder: parent, path, project }],
		}));
		const blocks = [...folderBlocks, ...projectBlocks];
		return byName
			? interleaveByName(blocks)
			: blocks.flatMap((block) => block.rows);
	};
	const sections: SidebarProjectSection<P>[] = [];
	for (const row of rowsOf(tree.folders, tree.ungrouped, null, [])) {
		const last = sections.at(-1);
		if (last && last.folder === row.folder) {
			last.projects.push(row.project);
			continue;
		}
		sections.push({
			key: `${row.folder?.key ?? "loose"}:${row.project.id}`,
			folder: row.folder,
			path: row.path,
			projects: [row.project],
		});
	}
	return sections;
}
