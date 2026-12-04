import type { Pane, WorkspaceStore } from "@organon/panes";
import type { StoreApi } from "zustand/vanilla";
import type { FilePaneData, FilePosition, PaneViewerData } from "../../types";

export function isPersistentFilesPane(
	pane: Pick<Pane<PaneViewerData>, "kind" | "data">,
): boolean {
	return (
		pane.kind === "files" ||
		(pane.kind === "file" &&
			(pane.data as FilePaneData).persistentFilesView === true)
	);
}

export function findPersistentFilesPane(
	state: Pick<WorkspaceStore<PaneViewerData>, "tabs">,
) {
	for (const tab of state.tabs) {
		const pane = Object.values(tab.panes).find(isPersistentFilesPane);
		if (pane) return { tabId: tab.id, pane };
	}
	return null;
}

export function persistentFileData(
	filePath: string,
	position?: FilePosition,
): FilePaneData {
	const pendingPosition =
		position && Number.isFinite(position.line)
			? {
					line: Math.max(1, Math.trunc(position.line)),
					...(position.column !== undefined && Number.isFinite(position.column)
						? { column: Math.max(1, Math.trunc(position.column)) }
						: {}),
				}
			: undefined;
	return {
		filePath,
		mode: "editor",
		persistentFilesView: true,
		...(pendingPosition
			? { pendingPosition, viewId: "code", forceViewId: undefined }
			: {}),
	};
}

/** Retains the pane and tab identity when changing between tree-only and file views. */
export function setPersistentFilesView(
	store: Pick<StoreApi<WorkspaceStore<PaneViewerData>>, "getState">,
	data?: FilePaneData,
	paneId?: string,
): string {
	const state = store.getState();
	const current = paneId
		? state.getPane(paneId)
		: findPersistentFilesPane(state);
	if (!current) {
		const id = crypto.randomUUID();
		state.addTab({
			panes: [
				{ id, kind: data ? "file" : "files", data: data ?? { kind: "files" } },
			],
		});
		return id;
	}
	state.setPanePinned({ paneId: current.pane.id, pinned: false });
	state.replacePane({
		tabId: current.tabId,
		paneId: current.pane.id,
		newPane: {
			...current.pane,
			id: current.pane.id,
			kind: data ? "file" : "files",
			pinned: false,
			titleOverride: undefined,
			data: data ?? { kind: "files" },
		},
	});
	state.setActivePane({ tabId: current.tabId, paneId: current.pane.id });
	return current.pane.id;
}
