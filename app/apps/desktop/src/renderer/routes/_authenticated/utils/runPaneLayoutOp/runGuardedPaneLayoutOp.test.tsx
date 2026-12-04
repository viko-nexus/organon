import { expect, test } from "bun:test";
import { createWorkspaceStore } from "@organon/panes";
import { Alerter } from "@organon/ui/atoms/Alert";
import {
	act,
	cleanup,
	fireEvent,
	render,
	screen,
} from "@testing-library/react";
import {
	acquireDocument,
	releaseDocument,
} from "renderer/routes/_authenticated/_dashboard/v2-workspace/$workspaceId/state/fileDocumentStore/fileDocumentStore";
import type { PaneViewerData } from "renderer/routes/_authenticated/_dashboard/v2-workspace/$workspaceId/types";
import type { AppCollections } from "renderer/routes/_authenticated/providers/CollectionsProvider/collections";
import { registerV2PaneLayoutStore } from "renderer/stores/v2-pane-layout-stores";
import { runGuardedPaneLayoutOp } from "./runGuardedPaneLayoutOp";

test("CLI close guards its actual dirty main Files target when sidebar Files also exists", async () => {
	const workspaceId = crypto.randomUUID();
	const path = "/workspace/main.txt";
	const main = createWorkspaceStore<PaneViewerData>();
	main.getState().addTab({
		panes: [
			{
				id: "main-files",
				kind: "file",
				data: { filePath: path, mode: "editor", persistentFilesView: true },
			},
		],
	});
	const sidebar = createWorkspaceStore<PaneViewerData>();
	sidebar.getState().addTab({
		panes: [{ id: "sidebar-files", kind: "files", data: { kind: "files" } }],
	});
	const unregisterMain = registerV2PaneLayoutStore(
		workspaceId,
		"paneLayout",
		main,
	);
	const unregisterSidebar = registerV2PaneLayoutStore(
		workspaceId,
		"rightPaneLayout",
		sidebar,
	);
	const client = {
		filesystem: {
			readFile: {
				query: async () => ({
					kind: "text",
					content: "original",
					revision: "one",
					byteLength: 8,
				}),
			},
		},
	} as unknown as Parameters<typeof acquireDocument>[2];
	const document = acquireDocument(workspaceId, path, client);
	await Promise.resolve();
	document.setContent("unsaved main edit");
	const row = { rightSidebarOpen: true };
	const collections = {
		v2WorkspaceLocalState: { get: () => row },
	} as unknown as Pick<AppCollections, "v2WorkspaceLocalState">;
	render(<Alerter />);
	try {
		let result: ReturnType<typeof runGuardedPaneLayoutOp> | undefined;
		await act(async () => {
			result = runGuardedPaneLayoutOp(collections, workspaceId, {
				type: "close",
				paneId: "main-files",
			});
		});
		expect(main.getState().getPane("main-files")?.pane.kind).toBe("file");
		expect(screen.getByRole("dialog").textContent).toContain("main.txt");
		await act(async () => {
			fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
		});
		await result;
		expect(main.getState().getPane("main-files")?.pane.kind).toBe("file");
		expect(document.dirty).toBe(true);
		expect(sidebar.getState().getPane("sidebar-files")?.pane.kind).toBe(
			"files",
		);
	} finally {
		cleanup();
		unregisterMain();
		unregisterSidebar();
		await document.reload();
		releaseDocument(workspaceId, path);
	}
});
