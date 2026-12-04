import type { WorkspaceStore } from "@organon/panes";
import type { StoreApi } from "zustand/vanilla";
import type { FilePaneData, FilePosition, PaneViewerData } from "../../types";
import { confirmFileViewChange } from "./confirmFileViewChange";
import { guardFileViewChange } from "./guardFileViewChange";
import {
	findPersistentFilesPane,
	persistentFileData,
	setPersistentFilesView,
} from "./persistentFilesView";

export function openPersistentFilesView(
	store: StoreApi<WorkspaceStore<PaneViewerData>>,
	filePath: string,
	position?: FilePosition,
	workspaceId?: string,
): boolean | Promise<boolean> {
	const current = findPersistentFilesPane(store.getState());
	const currentPath =
		current?.pane.kind === "file"
			? (current.pane.data as FilePaneData).filePath
			: undefined;
	return guardFileViewChange(
		store,
		() =>
			workspaceId && currentPath && currentPath !== filePath
				? confirmFileViewChange(workspaceId, currentPath)
				: true,
		() => {
			// A pane removed or changed while a confirmation was open no longer owns this request.
			if (current) {
				const latest = store.getState().getPane(current.pane.id)?.pane;
				if (!latest || latest.data !== current.pane.data) return;
			}
			if (currentPath === filePath && current?.pane.kind === "file") {
				const state = store.getState();
				if (position)
					state.setPaneData({
						paneId: current.pane.id,
						data: {
							...current.pane.data,
							...persistentFileData(filePath, position),
						},
					});
				state.setActivePane({ tabId: current.tabId, paneId: current.pane.id });
				return;
			}
			setPersistentFilesView(store, persistentFileData(filePath, position));
		},
	);
}
