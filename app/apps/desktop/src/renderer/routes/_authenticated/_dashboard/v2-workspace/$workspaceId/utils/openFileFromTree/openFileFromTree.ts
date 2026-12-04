import type { WorkspaceStore } from "@organon/panes";
import type { StoreApi } from "zustand/vanilla";
import type { PaneViewerData } from "../../types";
import { openPersistentFilesView } from "../persistentFilesView/openPersistentFilesView";

export function openFileFromTree({
	store,
	filePath,
	workspaceId,
}: {
	store: StoreApi<WorkspaceStore<PaneViewerData>>;
	filePath: string;
	sourcePaneId?: string;
	pin?: boolean;
	workspaceId?: string;
}): boolean | Promise<boolean> {
	return openPersistentFilesView(store, filePath, undefined, workspaceId);
}
