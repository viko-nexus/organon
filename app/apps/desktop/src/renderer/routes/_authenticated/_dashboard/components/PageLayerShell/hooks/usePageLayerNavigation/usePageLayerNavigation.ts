import { useNavigate } from "@tanstack/react-router";
import { useCallback } from "react";
import { useHostWorkspaces } from "renderer/routes/_authenticated/providers/HostWorkspacesProvider";
import { usePageLayerStore } from "renderer/stores/page-layer";

/** The workspace kept mounted under a layer, if it still exists. */
export function useBackgroundWorkspaceId(): string | null {
	const { workspaces } = useHostWorkspaces();
	const workspaceId = usePageLayerStore((state) => state.backgroundWorkspaceId);
	return workspaceId !== null &&
		workspaces.some((workspace) => workspace.id === workspaceId)
		? workspaceId
		: null;
}

/** Closes the open layer by going back to the workspace under it. */
export function useClosePageLayer(): () => void {
	const navigate = useNavigate();
	const workspaceId = useBackgroundWorkspaceId();
	return useCallback(() => {
		if (workspaceId) {
			void navigate({
				to: "/v2-workspace/$workspaceId",
				params: { workspaceId },
			});
		} else {
			void navigate({ to: "/new-workspace" });
		}
	}, [navigate, workspaceId]);
}
