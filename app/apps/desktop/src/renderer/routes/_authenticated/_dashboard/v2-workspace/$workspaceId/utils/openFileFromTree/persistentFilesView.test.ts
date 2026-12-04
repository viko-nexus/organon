import { expect, test } from "bun:test";
import { createWorkspaceStore } from "@organon/panes";
import type { FilePaneData, PaneViewerData } from "../../types";
import { openFileFromTree } from "./openFileFromTree";

test("ordinary and modified file opens reuse the same persistent Files pane and tab", () => {
	const store = createWorkspaceStore<PaneViewerData>();
	store.getState().addTab({
		panes: [
			{
				id: "chat",
				kind: "chat-v3",
				data: { terminalId: "chat", sessionId: null },
			},
		],
	});
	store.getState().addTab({
		panes: [{ id: "files", kind: "files", data: { kind: "files" } }],
	});
	const tabId = store.getState().activeTabId;
	if (!tabId) throw new Error("Expected the Files tab");
	openFileFromTree({ store, filePath: "/a.ts", sourcePaneId: "files" });
	expect(store.getState().getPane("files")?.tabId).toBe(tabId);
	openFileFromTree({ store, filePath: "/b.ts", pin: true });
	expect(store.getState().tabs).toHaveLength(2);
	expect(store.getState().getPane("files")?.pane.kind).toBe("file");
	expect(
		(store.getState().getPane("files")?.pane.data as FilePaneData).filePath,
	).toBe("/b.ts");
	expect(store.getState().getPane("chat")?.pane.kind).toBe("chat-v3");
});
