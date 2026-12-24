import { useQueryClient } from "@tanstack/react-query";
import { useCallback } from "react";
import { useProjectFolders } from "renderer/routes/_authenticated/_dashboard/components/DashboardSidebar/hooks/useProjectFolders";
import { addedProjectFolderKey } from "renderer/routes/_authenticated/_dashboard/components/DashboardSidebar/utils/groupProjectsIntoFolders";
import { useDashboardSidebarState } from "renderer/routes/_authenticated/hooks/useDashboardSidebarState";
import { useSidebarSelectedFolderStore } from "renderer/stores/sidebar-selected-folder";
import { hostProjectListQueryKey } from "../useHostProjectIds";

export interface ProjectSetupResult {
	projectId: string;
	repoPath: string;
	/** False when the folder was already a project and that one came back. */
	created?: boolean;
}

/**
 * Side effects to apply after a project is created or set up on a host:
 * make sure it shows up in the sidebar, and invalidate the cached host
 * project list so callers re-evaluate `needsSetup`. A new project has no
 * workspaces yet; the user creates one from the composer.
 *
 * With `placeInSelectedFolder`, a new project goes into the sidebar folder
 * selected there, or to the top level when none is, instead of the folder
 * that holds its repository on disk. A project that came back goes into the
 * selected folder too; with none selected it keeps a move made before
 * (addedProjectFolderKey).
 */
export function useFinalizeProjectSetup(options?: {
	placeInSelectedFolder?: boolean;
}) {
	const { ensureProjectInSidebar } = useDashboardSidebarState();
	const {
		isLoaded: assignmentsLoaded,
		assignments,
		assignProject,
	} = useProjectFolders();
	const queryClient = useQueryClient();
	const placeInSelectedFolder = options?.placeInSelectedFolder ?? false;

	return useCallback(
		(hostUrl: string, result: ProjectSetupResult) => {
			ensureProjectInSidebar(result.projectId);
			if (placeInSelectedFolder) {
				const folderKey = addedProjectFolderKey({
					selectedFolderKey: useSidebarSelectedFolderStore.getState().folderKey,
					repoPath: result.repoPath,
					created: result.created,
					assignedFolderKey: assignments[result.projectId],
					assignmentsLoaded,
				});
				if (folderKey) assignProject(result.projectId, folderKey);
			}
			void queryClient.invalidateQueries({
				queryKey: hostProjectListQueryKey(hostUrl),
			});
		},
		[
			ensureProjectInSidebar,
			assignments,
			assignmentsLoaded,
			assignProject,
			placeInSelectedFolder,
			queryClient,
		],
	);
}
