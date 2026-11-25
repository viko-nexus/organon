import type { DashboardSidebarProjectChild } from "../../types";
import { getProjectChildrenWorkspaces } from "../projectChildren";

/** The project whose list holds the workspace, or null. */
export function projectIdOfWorkspace(
	projects: readonly { id: string; children: DashboardSidebarProjectChild[] }[],
	workspaceId: string | null,
): string | null {
	if (!workspaceId) return null;
	return (
		projects.find((project) =>
			getProjectChildrenWorkspaces(project.children).some(
				(workspace) => workspace.id === workspaceId,
			),
		)?.id ?? null
	);
}

export const revealKeyOfFolder = (folderKey: string) => `folder:${folderKey}`;
export const revealKeyOfProject = (projectId: string) => `project:${projectId}`;

/**
 * Whether a collapsed folder or project shows open because it leads to the
 * open workspace. Only on screen: the saved state stays collapsed, and a row
 * closed again by hand (`dismissed`) stays closed while that workspace is open.
 */
export function revealsCollapsed(
	isCollapsed: boolean,
	leadsToActive: boolean,
	revealKey: string,
	dismissed: ReadonlySet<string>,
): boolean {
	return isCollapsed && leadsToActive && !dismissed.has(revealKey);
}
