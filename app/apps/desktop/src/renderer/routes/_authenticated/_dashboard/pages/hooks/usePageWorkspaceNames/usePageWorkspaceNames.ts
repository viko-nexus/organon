import { useMemo } from "react";
import { useHostWorkspaces } from "renderer/routes/_authenticated/providers/HostWorkspacesProvider";

/**
 * Workspace names for the pages workspace filter, and nothing else.
 * `page.list` returns workspace ids; names live in each host's SQLite, read
 * through the shared host fan-out, so this adds no fetching of its own.
 */
export function usePageWorkspaceNames(): Map<string, string> {
	const { workspaces: hostWorkspaces } = useHostWorkspaces();

	return useMemo(() => {
		const names = new Map<string, string>();
		for (const workspace of hostWorkspaces) {
			names.set(workspace.id, workspace.name);
		}
		return names;
	}, [hostWorkspaces]);
}
