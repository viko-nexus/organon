import { describe, expect, it } from "bun:test";
import type { Tab, WorkspaceState } from "@organon/panes";
import type { PaneViewerData } from "../../../../types";
import { withoutIncognitoPanes } from "./withoutIncognitoPanes";

const browser = (id: string, url: string, incognito = false) => ({
	id,
	kind: "browser",
	data: (incognito ? { url, incognito } : { url }) as PaneViewerData,
});

const tab = (
	id: string,
	panes: ReturnType<typeof browser>[],
): Tab<PaneViewerData> =>
	({
		id,
		createdAt: 0,
		activePaneId: panes[panes.length - 1]?.id ?? null,
		layout:
			panes.length === 1
				? { type: "pane", paneId: panes[0]?.id as string }
				: {
						type: "split",
						direction: "horizontal",
						first: { type: "pane", paneId: panes[0]?.id as string },
						second: { type: "pane", paneId: panes[1]?.id as string },
					},
		panes: Object.fromEntries(panes.map((pane) => [pane.id, pane])),
	}) as Tab<PaneViewerData>;

describe("withoutIncognitoPanes", () => {
	it("leaves a layout with no incognito pane untouched", () => {
		const state: WorkspaceState<PaneViewerData> = {
			version: 1,
			tabs: [tab("t1", [browser("p1", "https://a.example")])],
			activeTabId: "t1",
		};
		expect(withoutIncognitoPanes(state)).toBe(state);
	});

	it("drops a tab that holds only an incognito pane, and its selection", () => {
		const state: WorkspaceState<PaneViewerData> = {
			version: 1,
			tabs: [
				tab("t1", [browser("p1", "https://a.example")]),
				tab("t2", [browser("p2", "https://secret.example", true)]),
			],
			activeTabId: "t2",
		};
		const saved = withoutIncognitoPanes(state);
		expect(saved.tabs.map((t) => t.id)).toEqual(["t1"]);
		expect(saved.activeTabId).toBe("t1");
		expect(JSON.stringify(saved)).not.toContain("secret.example");
	});

	it("removes an incognito pane from a split and keeps the rest of the tab", () => {
		const state: WorkspaceState<PaneViewerData> = {
			version: 1,
			tabs: [
				tab("t1", [
					browser("p1", "https://a.example"),
					browser("p2", "https://secret.example", true),
				]),
			],
			activeTabId: "t1",
		};
		const saved = withoutIncognitoPanes(state);
		expect(Object.keys(saved.tabs[0]?.panes ?? {})).toEqual(["p1"]);
		expect(saved.tabs[0]?.layout).toEqual({ type: "pane", paneId: "p1" });
		expect(saved.tabs[0]?.activePaneId).toBe("p1");
		expect(JSON.stringify(saved)).not.toContain("secret.example");
	});
});
