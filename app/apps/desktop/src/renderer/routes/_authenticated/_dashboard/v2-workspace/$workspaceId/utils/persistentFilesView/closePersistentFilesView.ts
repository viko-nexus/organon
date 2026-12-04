import type { WorkspaceStore } from "@organon/panes";
import type { StoreApi } from "zustand/vanilla";
import type { FilePaneData, PaneViewerData } from "../../types";
import { confirmFileViewChange } from "./confirmFileViewChange";
import { guardFileViewChange } from "./guardFileViewChange";
import {
	isPersistentFilesPane,
	setPersistentFilesView,
} from "./persistentFilesView";

export function closePersistentFilesView(
	store: StoreApi<WorkspaceStore<PaneViewerData>>,
	paneId: string,
	workspaceId: string,
): boolean | Promise<boolean> {
	const current = store.getState().getPane(paneId)?.pane;
	if (!current || !isPersistentFilesPane(current)) return true;
	if (current.kind === "files") return false;
	const path = (current.data as FilePaneData).filePath;
	const result = guardFileViewChange(
		store,
		() => confirmFileViewChange(workspaceId, path),
		() => {
			if (store.getState().getPane(paneId)?.pane.data !== current.data) return;
			setPersistentFilesView(store, undefined, paneId);
		},
	);
	return result instanceof Promise ? result.then(() => false) : false;
}
