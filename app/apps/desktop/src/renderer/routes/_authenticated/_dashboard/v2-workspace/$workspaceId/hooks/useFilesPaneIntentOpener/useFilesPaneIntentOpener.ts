import { useEffect } from "react";
import { useCollections } from "renderer/routes/_authenticated/providers/CollectionsProvider";
import { runPaneLayoutOp } from "renderer/routes/_authenticated/utils/runPaneLayoutOp";
import { useFilesPaneIntent } from "renderer/stores/files-pane-intent";

/**
 * Shows the Files tab in the right sidebar when a sidebar project row or the
 * new workspace composer asked for it before navigating here. Waits for both
 * pane layouts so the tab lands in the restored sidebar rather than a
 * placeholder. A new workspace also gets a chat in the agent area, unless an
 * agent already opened one there.
 */
export function useFilesPaneIntentOpener({
	workspaceId,
	isLayoutReady,
	isAgentAreaEmpty,
	openNewChat,
}: {
	workspaceId: string;
	isLayoutReady: boolean;
	isAgentAreaEmpty: () => boolean;
	openNewChat: () => unknown;
}): void {
	const collections = useCollections();
	const pendingWorkspaceId = useFilesPaneIntent((s) => s.workspaceId);

	useEffect(() => {
		if (!isLayoutReady || pendingWorkspaceId !== workspaceId) return;
		const request = useFilesPaneIntent.getState().consume(workspaceId);
		if (!request) return;
		try {
			runPaneLayoutOp(collections, workspaceId, {
				type: "open",
				tool: "files",
			});
		} catch (error) {
			console.warn("[files-pane-intent] could not open the Files tab", error);
		}
		if (request.openChat && isAgentAreaEmpty()) void openNewChat();
	}, [
		collections,
		isLayoutReady,
		pendingWorkspaceId,
		workspaceId,
		isAgentAreaEmpty,
		openNewChat,
	]);
}
