import type { WorkspaceState } from "@organon/panes";
import type {
	PaneLayoutOp,
	PaneLayoutOpResult,
} from "@organon/shared/pane-layout-ops";
import type {
	FilePaneData,
	PaneViewerData,
} from "renderer/routes/_authenticated/_dashboard/v2-workspace/$workspaceId/types";
import { confirmFileViewChange } from "renderer/routes/_authenticated/_dashboard/v2-workspace/$workspaceId/utils/persistentFilesView/confirmFileViewChange";
import { guardFileViewChange } from "renderer/routes/_authenticated/_dashboard/v2-workspace/$workspaceId/utils/persistentFilesView/guardFileViewChange";
import { findPersistentFilesPane } from "renderer/routes/_authenticated/_dashboard/v2-workspace/$workspaceId/utils/persistentFilesView/persistentFilesView";
import type { AppCollections } from "renderer/routes/_authenticated/providers/CollectionsProvider/collections";
import {
	getV2PaneLayoutStore,
	type PaneLayoutSlot,
} from "renderer/stores/v2-pane-layout-stores";
import { runPaneLayoutOp } from "./runPaneLayoutOp";
import { PaneLayoutOpError } from "./utils/applyPaneLayoutOp";

/** Mutating file requests from the CLI use the same dirty guard as tree/chat opens. */
export async function runGuardedPaneLayoutOp(
	collections: Pick<AppCollections, "v2WorkspaceLocalState">,
	workspaceId: string,
	op: PaneLayoutOp,
	isCurrent: () => boolean,
): Promise<PaneLayoutOpResult> {
	const expired = () =>
		new PaneLayoutOpError("PRECONDITION_FAILED", "The layout request expired.");
	if (!isCurrent()) throw expired();
	const read = (slot: PaneLayoutSlot) => {
		const store = getV2PaneLayoutStore(workspaceId, slot);
		// Collection reads already heal persisted pane structure, as runPaneLayoutOp expects.
		const layout =
			store?.getState() ??
			(collections.v2WorkspaceLocalState.get(workspaceId)?.[slot] as
				| WorkspaceState<PaneViewerData>
				| undefined);
		const targetTab =
			op.type === "close"
				? layout?.tabs.find((tab) => tab.panes[op.paneId])
				: undefined;
		return {
			store,
			current:
				op.type === "close"
					? targetTab
						? { tabId: targetTab.id, pane: targetTab.panes[op.paneId] }
						: null
					: layout
						? findPersistentFilesPane(layout)
						: null,
			slot,
		};
	};
	const sidebar = read("rightPaneLayout");
	const selected = sidebar.current ? sidebar : read("paneLayout");
	const { store, current, slot } = selected;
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
		() => confirmFileViewChange(workspaceId, path, isCurrent),
		() => {
			if (!isCurrent()) throw expired();
			if (read(slot).current?.pane.data !== current.pane.data) return;
			result = runPaneLayoutOp(collections, workspaceId, op);
		},
	);
	if (result) return result;
	if (!isCurrent()) throw expired();
	throw new PaneLayoutOpError(
		"PRECONDITION_FAILED",
		"The layout change was not applied.",
	);
}
