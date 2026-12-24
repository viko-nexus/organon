import { useLiveQuery } from "@tanstack/react-db";
import { useMemo } from "react";
import { resolveProjectIconUrl } from "renderer/hooks/host-projects/resolveProjectIconUrl";
import { useHostProjects } from "renderer/hooks/host-projects/useHostProjects";
import { useCollections } from "renderer/routes/_authenticated/providers/CollectionsProvider";
import type { DashboardSidebarHiddenProject } from "../../types";

/**
 * The sidebar's projects in its order, and the hidden ones, without the
 * workspaces: what the sidebar and Settings > Projects both list.
 */
export function useSidebarProjectList() {
	const collections = useCollections();
	// Placement (order/collapse) is local; project identity comes from the
	// host fan-out (useHostProjects) — projects are fully local, so the
	// sidebar joins the two in JS on the project id.
	const { data: sidebarProjectRows = [] } = useLiveQuery(
		(q) =>
			q
				.from({ sidebarProjects: collections.v2SidebarProjects })
				.select(({ sidebarProjects }) => ({
					projectId: sidebarProjects.projectId,
					isCollapsed: sidebarProjects.isCollapsed,
					isHidden: sidebarProjects.isHidden,
					tabOrder: sidebarProjects.tabOrder,
				})),
		[collections],
	);
	// Sorted in JS, not via the query's orderBy: the incremental orderBy
	// does not reliably re-sort on row inserts/renumbers (a newly added
	// project stayed appended at the bottom until reload), and tabOrders
	// can collide (bulk ensure paths mint duplicates) so ties need a
	// stable secondary key. Workspaces/sections don't need this — the
	// project-tree builder re-sorts them by tabOrder itself.
	const orderedSidebarProjectRows = useMemo(
		() =>
			[...sidebarProjectRows].sort(
				(left, right) =>
					left.tabOrder - right.tabOrder ||
					left.projectId.localeCompare(right.projectId),
			),
		[sidebarProjectRows],
	);

	const { projects: hostProjects } = useHostProjects();

	const hostProjectsByKey = useMemo(
		() => new Map(hostProjects.map((project) => [project.projectKey, project])),
		[hostProjects],
	);
	const sidebarProjects = useMemo(
		() =>
			orderedSidebarProjectRows.flatMap((row) => {
				// A hidden project keeps its placement rows but renders nowhere;
				// it comes back through the "hidden projects" restore list.
				if (row.isHidden) return [];
				const project = hostProjectsByKey.get(row.projectId);
				// No host serves it: stale placement row (deleted project) — drop
				// it, same as the old inner join did.
				if (!project) return [];
				return [
					{
						id: project.projectKey,
						name: project.name,
						githubOwner: project.repoOwner,
						githubRepoName: project.repoName,
						iconUrl: resolveProjectIconUrl(project),
						color: project.color,
						createdAt: new Date(project.createdAt),
						updatedAt: new Date(project.updatedAt),
						isCollapsed: row.isCollapsed,
						repoPath: project.repoPath ?? null,
					},
				];
			}),
		[orderedSidebarProjectRows, hostProjectsByKey],
	);
	const hiddenProjects = useMemo<DashboardSidebarHiddenProject[]>(
		() =>
			orderedSidebarProjectRows.flatMap((row) => {
				if (!row.isHidden) return [];
				const project = hostProjectsByKey.get(row.projectId);
				if (!project) return [];
				return [
					{
						id: project.projectKey,
						name: project.name,
						iconUrl: resolveProjectIconUrl(project),
						color: project.color,
					},
				];
			}),
		[orderedSidebarProjectRows, hostProjectsByKey],
	);

	return { orderedSidebarProjectRows, sidebarProjects, hiddenProjects };
}
