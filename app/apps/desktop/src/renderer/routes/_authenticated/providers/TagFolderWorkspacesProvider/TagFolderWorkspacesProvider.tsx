import { useStableList } from "@organon/chat-ui/hooks/useStableList";
import { createContext, type ReactNode, useContext, useMemo } from "react";
import { useHostWorkspaces } from "renderer/routes/_authenticated/providers/HostWorkspacesProvider";
import type { TagFolderWorkspaceInput } from "renderer/routes/_authenticated/utils/workspaceTagFolders";

export interface TagFolderWorkspacesValue {
	/** Host rows: the list every folder-membership pass reads. */
	workspaces: TagFolderWorkspaceInput[];
	/** False until the host fan-out has answered. */
	isReady: boolean;
}

export const TagFolderWorkspacesContext =
	createContext<TagFolderWorkspacesValue | null>(null);

function sameTags(
	left: readonly string[] | null | undefined,
	right: readonly string[] | null | undefined,
): boolean {
	if (left === right) return true;
	if (!left || !right) return false;
	return (
		left.length === right.length && left.every((tag, i) => tag === right[i])
	);
}

function sameWorkspace(
	left: TagFolderWorkspaceInput,
	right: TagFolderWorkspaceInput,
): boolean {
	return (
		left.id === right.id &&
		left.projectId === right.projectId &&
		sameTags(left.tags, right.tags)
	);
}

/**
 * The host fan-out as the one workspace list every folder-membership pass
 * derives from, once for the window. The sidebar mounts a consumer per row,
 * so the list keeps its identity while its content is unchanged.
 */
export function TagFolderWorkspacesProvider({
	children,
}: {
	children: ReactNode;
}) {
	const { workspaces: hostWorkspaces, isReady } = useHostWorkspaces();
	const workspaces = useStableList(
		useMemo(
			() =>
				hostWorkspaces.map((workspace) => ({
					id: workspace.id,
					projectId: workspace.projectId,
					tags: workspace.tags,
				})),
			[hostWorkspaces],
		),
		sameWorkspace,
	);
	const value = useMemo<TagFolderWorkspacesValue>(
		() => ({ workspaces, isReady }),
		[isReady, workspaces],
	);
	return (
		<TagFolderWorkspacesContext.Provider value={value}>
			{children}
		</TagFolderWorkspacesContext.Provider>
	);
}

export function useTagFolderWorkspaces(): TagFolderWorkspacesValue {
	const value = useContext(TagFolderWorkspacesContext);
	if (!value) {
		throw new Error(
			"useTagFolderWorkspaces must be used within TagFolderWorkspacesProvider",
		);
	}
	return value;
}
