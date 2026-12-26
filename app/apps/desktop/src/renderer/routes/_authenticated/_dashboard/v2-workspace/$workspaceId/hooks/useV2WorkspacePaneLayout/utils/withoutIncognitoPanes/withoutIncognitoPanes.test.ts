import { describe, expect, it } from "bun:test";
import type { Tab, WorkspaceState } from "@organon/panes";
import type { PaneViewerData } from "../../../../types";
import {
	removedIncognitoPaneIds,
	withoutIncognitoPanes,
	withoutRetiredPanes,
} from "./withoutIncognitoPanes";

const browser = (id: string, url: string, incognito = false) => ({
	id,
	kind: "browser",
	data: (incognito ? { url, incognito } : { url }) as PaneViewerData,
});

const tab = (
	id: string,
	panes: { id: string; kind: string; data: PaneViewerData }[],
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

describe("withoutRetiredPanes", () => {
	const page = (id: string, kind: "page" | "pages-list") => ({
		id,
		kind,
		data: { slug: "report" } as unknown as PaneViewerData,
	});

	it("drops old Page panes from a saved layout and keeps the rest", () => {
		const state: WorkspaceState<PaneViewerData> = {
			version: 1,
			tabs: [
				tab("t1", [browser("p1", "https://a.example"), page("p2", "page")]),
				tab("t2", [page("p3", "pages-list")]),
			],
			activeTabId: "t2",
		};
		const loaded = withoutRetiredPanes(state);
		expect(loaded.tabs.map((t) => t.id)).toEqual(["t1"]);
		expect(loaded.activeTabId).toBe("t1");
		expect(Object.keys(loaded.tabs[0]?.panes ?? {})).toEqual(["p1"]);
		expect(loaded.tabs[0]?.layout).toEqual({ type: "pane", paneId: "p1" });
	});

	it("leaves a layout without Page panes untouched", () => {
		const state: WorkspaceState<PaneViewerData> = {
			version: 1,
			tabs: [tab("t1", [browser("p1", "https://a.example")])],
			activeTabId: "t1",
		};
		expect(withoutRetiredPanes(state)).toBe(state);
	});
});

describe("removedIncognitoPaneIds", () => {
	const state = (
		...tabs: Tab<PaneViewerData>[]
	): WorkspaceState<PaneViewerData> => ({
		version: 1,
		tabs,
		activeTabId: tabs[0]?.id ?? null,
	});

	it("names an incognito pane that left the layout, and no other pane", () => {
		const before = state(
			tab("t1", [browser("plain", "https://a.example")]),
			tab("t2", [browser("secret", "https://b.example", true)]),
			tab("t3", [browser("kept", "https://c.example", true)]),
		);
		const after = state(
			tab("t3", [browser("kept", "https://c.example", true)]),
		);
		expect(removedIncognitoPaneIds(before, after)).toEqual(["secret"]);
	});

	it("does not name an incognito pane that only moved to another tab", () => {
		const before = state(
			tab("t1", [browser("secret", "https://b.example", true)]),
		);
		const after = state(
			tab("t2", [browser("secret", "https://b.example", true)]),
		);
		expect(removedIncognitoPaneIds(before, after)).toEqual([]);
	});
});
