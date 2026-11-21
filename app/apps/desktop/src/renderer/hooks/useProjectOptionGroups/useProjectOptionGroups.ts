import { useMemo } from "react";
import { useProjectFolders } from "renderer/routes/_authenticated/_dashboard/components/DashboardSidebar/hooks/useProjectFolders";
import { groupProjectOptions } from "./groupProjectOptions";

/**
 * Groups a project dropdown the way the sidebar does. Each item's cmdk value
 * should be unique (two projects can share a name) and carry the heading as a
 * keyword, so searching a folder name finds its projects.
 */
export function useProjectOptionGroups<P extends { id: string; name: string }>(
	projects: readonly P[],
	repoPathOf: (project: P) => string | null | undefined,
) {
	const { assignments, settings } = useProjectFolders();
	// biome-ignore lint/correctness/useExhaustiveDependencies: repoPathOf is a plain accessor
	return useMemo(
		() => groupProjectOptions(projects, repoPathOf, { assignments, settings }),
		[projects, assignments, settings],
	);
}
