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

for (const action of ["Cancel", "Don't Save", "Save"] as const) {
	test(`CLI close keeps dirty main Files and sidebar Files on ${action === "Don't Save" ? "expired confirmation" : action}`, async () => {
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
		let finishSave!: (result: { ok: true; revision: string }) => void;
		const pendingSave = new Promise<{ ok: true; revision: string }>(
			(resolve) => {
				finishSave = resolve;
			},
		);
		const client = {
			filesystem: {
				writeFile: { mutate: () => pendingSave },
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
			let result!: Promise<unknown>;
			const deadline = Date.now() + 10_000;
			let time = deadline - 1;
			await act(async () => {
				result = runGuardedPaneLayoutOp(
					collections,
					workspaceId,
					{
						type: "close",
						paneId: "main-files",
					},
					() => time < deadline,
				).catch((error: unknown) => error);
			});
			expect(main.getState().getPane("main-files")?.pane.kind).toBe("file");
			expect(screen.getByRole("dialog").textContent).toContain("main.txt");
			if (action === "Don't Save") time = deadline;
			await act(async () => {
				fireEvent.click(screen.getByRole("button", { name: action }));
			});
			if (action === "Save") {
				await act(async () => {
					fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" });
					const overlay = screen.getByRole("dialog").previousElementSibling;
					if (!overlay) throw new Error("Missing dialog overlay");
					fireEvent.pointerDown(overlay);
				});
				expect(screen.queryByRole("dialog")).not.toBeNull();
				expect(
					screen
						.getByRole("button", { name: "Loading..." })
						.hasAttribute("disabled"),
				).toBe(true);
				expect(document.dirty).toBe(true);
				time = deadline;
				await act(async () => finishSave({ ok: true, revision: "two" }));
			}
			expect(await result).toEqual(
				expect.objectContaining({ code: "PRECONDITION_FAILED" }),
			);
			expect(main.getState().getPane("main-files")?.pane.kind).toBe("file");
			expect(document.dirty).toBe(action !== "Save");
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
}
