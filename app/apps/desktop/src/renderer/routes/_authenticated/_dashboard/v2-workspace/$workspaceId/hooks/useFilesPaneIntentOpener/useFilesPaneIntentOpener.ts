import { useEffect } from "react";
import { useCollections } from "renderer/routes/_authenticated/providers/CollectionsProvider";
import { runPaneLayoutOp } from "renderer/routes/_authenticated/utils/runPaneLayoutOp";
import { useFilesPaneIntent } from "renderer/stores/files-pane-intent";

/**
 * Shows the Files tab in the right sidebar when a sidebar project row asked
 * for it before navigating here. Waits for both pane layouts so the tab lands
 * in the restored sidebar rather than a placeholder.
 */
export function useFilesPaneIntentOpener({
	workspaceId,
	isLayoutReady,
}: {
	workspaceId: string;
	isLayoutReady: boolean;
}): void {
	const collections = useCollections();
	const pendingWorkspaceId = useFilesPaneIntent((s) => s.workspaceId);

	useEffect(() => {
		if (!isLayoutReady || pendingWorkspaceId !== workspaceId) return;
		if (!useFilesPaneIntent.getState().consume(workspaceId)) return;
		try {
			runPaneLayoutOp(collections, workspaceId, {
				type: "open",
				tool: "files",
			});
		} catch (error) {
			console.warn("[files-pane-intent] could not open the Files tab", error);
		}
	}, [collections, isLayoutReady, pendingWorkspaceId, workspaceId]);
}
