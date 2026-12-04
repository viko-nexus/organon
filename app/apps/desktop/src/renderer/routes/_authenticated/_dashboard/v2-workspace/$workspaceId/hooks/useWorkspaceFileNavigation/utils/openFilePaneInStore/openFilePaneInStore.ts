import type { WorkspaceStore } from "@organon/panes";
import type { StoreApi } from "zustand/vanilla";
import type { FilePosition, PaneViewerData } from "../../../../types";
import { openPersistentFilesView } from "../../../../utils/persistentFilesView/openPersistentFilesView";

export function openFilePaneInStore(
	store: StoreApi<WorkspaceStore<PaneViewerData>>,
	filePath: string,
	_openInNewTab?: boolean,
	position?: FilePosition,
	workspaceId?: string,
): boolean | Promise<boolean> {
	return openPersistentFilesView(store, filePath, position, workspaceId);
}
