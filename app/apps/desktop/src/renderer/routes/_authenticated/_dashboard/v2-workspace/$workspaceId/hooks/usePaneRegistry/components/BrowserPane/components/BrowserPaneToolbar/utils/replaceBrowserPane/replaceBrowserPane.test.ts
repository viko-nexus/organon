import { describe, expect, it } from "bun:test";
import { createWorkspaceStore } from "@organon/panes";
import type { PaneViewerData } from "renderer/routes/_authenticated/_dashboard/v2-workspace/$workspaceId/types";
import { replaceBrowserPane } from "./replaceBrowserPane";

describe("replaceBrowserPane", () => {
	for (const pinned of [false, true]) {
		it(`replaces a ${pinned ? "pinned" : "unpinned"} browser with a pull request in the same split`, () => {
			const store = createWorkspaceStore<PaneViewerData>();
			store.getState().addTab({
				id: "tab",
				panes: [
					{
						id: "browser",
						kind: "browser",
						data: { url: "https://github.com/o/r/pull/1" },
						pinned,
					},
				],
			});
			store.getState().splitPane({
				tabId: "tab",
				paneId: "browser",
				position: "right",
				newPane: {
					id: "neighbor",
					kind: "pull-request",
					data: { repoFullName: "organon-sh/organon", number: 2 },
				},
			});
			const before = store.getState().tabs[0];
			replaceBrowserPane(store, "tab", "browser", {
				id: "native",
				kind: "pull-request",
				data: { repoFullName: "organon-sh/organon", number: 1 },
			});
			const after = store.getState().tabs[0];
			expect(store.getState().tabs).toHaveLength(1);
			expect(Object.keys(after.panes).sort()).toEqual(["native", "neighbor"]);
			expect(after.panes.neighbor).toEqual(before.panes.neighbor);
			expect(after.panes.native.pinned).toBe(pinned);
			expect(after.activePaneId).toBe("native");
			expect(JSON.stringify(after.layout)).toBe(
				JSON.stringify(before.layout).replace('"browser"', '"native"'),
			);
		});
	}
	it("ignores a stale browser callback after replacement", () => {
		const store = createWorkspaceStore<PaneViewerData>();
		store.getState().addTab({
			id: "tab",
			panes: [
				{
					id: "native",
					kind: "pull-request",
					data: { repoFullName: "organon-sh/organon", number: 1 },
				},
			],
		});
		const before = store.getState();
		replaceBrowserPane(store, "tab", "native", {
			kind: "pull-request",
			data: { repoFullName: "organon-sh/organon", number: 9 },
		});
		expect(store.getState()).toBe(before);
	});
});
