import { useLingui } from "@lingui/react/macro";
import { toast } from "@organon/ui/sonner";
import { useCallback } from "react";
import { useOpenNewWorkspaceForLocalProject } from "renderer/hooks/useOpenNewWorkspace";
import { getBaseName } from "renderer/lib/pathBasename";
import type { ProjectSetupResult } from "renderer/react-query/projects";
import { useSidebarProjectHighlightStore } from "renderer/stores/sidebar-project-highlight";

/**
 * After "Open project": selects the project for a new workspace. A folder that
 * was already a project is pointed at in the sidebar instead of reported as new.
 */
export function useShowImportedProject() {
	const { t } = useLingui();
	const openNewWorkspace = useOpenNewWorkspaceForLocalProject();
	const highlight = useSidebarProjectHighlightStore((s) => s.highlight);

	return useCallback(
		(result: ProjectSetupResult) => {
			openNewWorkspace(result.projectId);
			if (result.created === false) {
				highlight(result.projectId);
				const name = getBaseName(result.repoPath);
				toast.info(
					t({ message: `"${name}" is already in Organon. It is selected.` }),
				);
				return;
			}
			toast.success(t({ message: "Project imported and selected." }));
		},
		[openNewWorkspace, highlight, t],
	);
}
