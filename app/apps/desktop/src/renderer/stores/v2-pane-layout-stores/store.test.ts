import { describe, expect, it } from "bun:test";
import { createWorkspaceStore } from "@organon/panes";
import type { PaneViewerData } from "renderer/routes/_authenticated/_dashboard/v2-workspace/$workspaceId/types";
import { isPaneInMountedLayouts, registerV2PaneLayoutStore } from "./store";

describe("isPaneInMountedLayouts", () => {
	it("finds a pane in any mounted layout, and not after it unmounts", () => {
		const store = createWorkspaceStore<PaneViewerData>();
		store.getState().addTab({
			panes: [
				{
					id: "pane-x",
					kind: "browser",
					data: { url: "https://example.com" } as PaneViewerData,
				},
			],
		});
		const unregister = registerV2PaneLayoutStore(
			"ws-a",
			"rightPaneLayout",
			store,
		);
		expect(isPaneInMountedLayouts("pane-x")).toBe(true);
		expect(isPaneInMountedLayouts("pane-y")).toBe(false);
		unregister();
		expect(isPaneInMountedLayouts("pane-x")).toBe(false);
	});
});
