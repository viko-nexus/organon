import { useNavigate } from "@tanstack/react-router";
import { useCallback } from "react";
import { useHostWorkspaces } from "renderer/routes/_authenticated/providers/HostWorkspacesProvider";
import { usePageLayerStore } from "renderer/stores/page-layer";

type HostWorkspaces = ReturnType<typeof useHostWorkspaces>;

/**
 * The saved id, or null once a connected host's full list has loaded
 * without it (the workspace was deleted). While a host is reconnecting the
 * list is not trusted, so the id is kept.
 */
export function liveBackgroundWorkspaceId(
	id: string | null,
	{ workspaces, isReady, hostsSettled, cache }: HostWorkspaces,
): string | null {
	if (!id || !isReady || !hostsSettled || !cache.hasLiveTargets) return id;
	return workspaces.some((workspace) => workspace.id === id) ? id : null;
}

/** The workspace kept mounted under a layer: the last one open, if it still exists. */
export function useBackgroundWorkspaceId(): string | null {
	const id = usePageLayerStore((state) => state.backgroundWorkspaceId);
	return liveBackgroundWorkspaceId(id, useHostWorkspaces());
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
