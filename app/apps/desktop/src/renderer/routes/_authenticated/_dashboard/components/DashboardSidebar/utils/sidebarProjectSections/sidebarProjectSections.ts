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
	/** The projects directly in this folder, in sidebar order. */
	projects: P[];
}

/**
 * The sidebar's project tree as a flat list of sections, in the sidebar's
 * order: folders by name, subfolders after their folder, projects in drag
 * order (or A-Z, mixed with the folders, when sorted by name).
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
	const sections: SidebarProjectSection<P>[] = [];
	const addFolder = (folder: ProjectFolder<P>, path: string[]) => {
		const own = [...path, folder.label];
		sections.push({
			key: folder.key,
			folder,
			path: own,
			projects: folder.projects,
		});
		for (const child of folder.folders) addFolder(child, own);
	};
	const addLoose = (project: P) => {
		const last = sections.at(-1);
		if (last && last.folder === null) last.projects.push(project);
		else
			sections.push({
				key: `loose:${project.id}`,
				folder: null,
				path: [],
				projects: [project],
			});
	};
	type Item = { folder: ProjectFolder<P> } | { project: P };
	const blocks: { name: string; rows: Item[] }[] = [
		...tree.folders.map((folder) => ({
			name: folder.label,
			rows: [{ folder }],
		})),
		...tree.ungrouped.map((project) => ({
			name: project.name,
			rows: [{ project }],
		})),
	];
	const items = byName
		? interleaveByName(blocks)
		: blocks.flatMap((block) => block.rows);
	for (const item of items) {
		if ("folder" in item) addFolder(item.folder, []);
		else addLoose(item.project);
	}
	return sections;
}
