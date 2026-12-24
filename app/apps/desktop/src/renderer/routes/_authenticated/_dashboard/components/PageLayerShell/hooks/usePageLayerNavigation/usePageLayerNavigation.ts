import { useNavigate } from "@tanstack/react-router";
import { useCallback } from "react";
import { usePageLayerStore } from "renderer/stores/page-layer";

/**
 * The workspace kept mounted under a layer: the last one open. It is not
 * dropped when the host list briefly lacks it (a host reconnecting); the
 * workspace scope decides "gone" the way the workspace route does.
 */
export function useBackgroundWorkspaceId(): string | null {
	return usePageLayerStore((state) => state.backgroundWorkspaceId);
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
