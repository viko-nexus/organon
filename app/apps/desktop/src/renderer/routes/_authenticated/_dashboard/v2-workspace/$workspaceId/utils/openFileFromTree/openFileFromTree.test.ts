import { describe, expect, it } from "bun:test";
import { createWorkspaceStore } from "@organon/panes";
import type { FilePaneData, PaneViewerData } from "../../types";
import { openFileFromTree } from "./openFileFromTree";

describe("openFileFromTree", () => {
	it.each([
		false,
		true,
	])("replaces the selected file without creating another tab (modifier: %s)", (pin) => {
		const store = createWorkspaceStore<PaneViewerData>();
		openFileFromTree({ store, filePath: "/a.ts" });
		const first = store.getState().getActivePane();
		openFileFromTree({ store, filePath: "/b.ts", pin });
		const next = store.getState().getActivePane();
		expect(store.getState().tabs).toHaveLength(1);
		expect(next?.pane.id).toBe(first?.pane.id);
		expect(next?.tabId).toBe(first?.tabId);
		expect((next?.pane.data as FilePaneData).filePath).toBe("/b.ts");
	});

	it("keeps the existing Files pane ID and leaves legacy pinned files untouched", () => {
		const store = createWorkspaceStore<PaneViewerData>();
		store.getState().addTab({
			panes: [
				{
					id: "old",
					kind: "file",
					pinned: true,
					data: { filePath: "/old.ts", mode: "editor" },
				},
			],
		});
		store.getState().addTab({
			panes: [{ id: "files", kind: "files", data: { kind: "files" } }],
		});
		openFileFromTree({ store, filePath: "/a.ts", sourcePaneId: "files" });
		expect(store.getState().getPane("files")?.pane.kind).toBe("file");
		expect(
			(store.getState().getPane("old")?.pane.data as FilePaneData).filePath,
		).toBe("/old.ts");
		expect(store.getState().tabs).toHaveLength(2);
	});
});
