import type {
	PaneLayoutOp,
	PaneLayoutOpResult,
} from "@organon/shared/pane-layout-ops";
import type { FilePaneData } from "renderer/routes/_authenticated/_dashboard/v2-workspace/$workspaceId/types";
import { confirmFileViewChange } from "renderer/routes/_authenticated/_dashboard/v2-workspace/$workspaceId/utils/persistentFilesView/confirmFileViewChange";
import { guardFileViewChange } from "renderer/routes/_authenticated/_dashboard/v2-workspace/$workspaceId/utils/persistentFilesView/guardFileViewChange";
import { findPersistentFilesPane } from "renderer/routes/_authenticated/_dashboard/v2-workspace/$workspaceId/utils/persistentFilesView/persistentFilesView";
import type { AppCollections } from "renderer/routes/_authenticated/providers/CollectionsProvider/collections";
import { getV2PaneLayoutStore } from "renderer/stores/v2-pane-layout-stores";
import { runPaneLayoutOp } from "./runPaneLayoutOp";

/** Mutating file requests from the CLI use the same dirty guard as tree/chat opens. */
export async function runGuardedPaneLayoutOp(
	collections: Pick<AppCollections, "v2WorkspaceLocalState">,
	workspaceId: string,
	op: PaneLayoutOp,
): Promise<PaneLayoutOpResult> {
	const row = collections.v2WorkspaceLocalState.get(workspaceId);
	const store = getV2PaneLayoutStore(workspaceId, "rightPaneLayout");
	const layout = store?.getState() ?? row?.rightPaneLayout;
	const current = layout ? findPersistentFilesPane(layout) : null;
	const closesFile = op.type === "close" && current?.pane.id === op.paneId;
	const opensFile = op.type === "open" && op.tool === "file";
	if (!current || current.pane.kind !== "file" || (!closesFile && !opensFile))
		return runPaneLayoutOp(collections, workspaceId, op);
	const path = (current.pane.data as FilePaneData).filePath;
	if (opensFile && op.path === path)
		return runPaneLayoutOp(collections, workspaceId, op);
	let result: PaneLayoutOpResult | undefined;
	const owner = store ?? collections.v2WorkspaceLocalState;
	await guardFileViewChange(
		owner,
		() => confirmFileViewChange(workspaceId, path),
		() => {
			const latest =
				store?.getState() ??
				collections.v2WorkspaceLocalState.get(workspaceId)?.rightPaneLayout;
			if (
				!latest ||
				findPersistentFilesPane(latest)?.pane.data !== current.pane.data
			)
				return;
			result = runPaneLayoutOp(collections, workspaceId, op);
		},
	);
	return result ?? runPaneLayoutOp(collections, workspaceId, { type: "list" });
}
