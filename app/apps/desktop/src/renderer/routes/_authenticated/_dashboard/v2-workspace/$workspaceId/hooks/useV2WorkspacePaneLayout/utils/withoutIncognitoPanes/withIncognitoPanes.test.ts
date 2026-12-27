import { describe, expect, it } from "bun:test";
import type { Tab, WorkspaceState } from "@organon/panes";
import type { PaneViewerData } from "../../../../types";
import {
	holdIncognitoPanes,
	releaseIncognitoPanes,
	withIncognitoPanes,
	withoutIncognitoPanes,
} from "./withoutIncognitoPanes";

const browser = (id: string, incognito = false) => ({
	id,
	kind: "browser",
	data: { url: `http://127.0.0.1/${id}`, ...(incognito ? { incognito } : {}) },
});
const tab = (id: string, ...panes: ReturnType<typeof browser>[]) =>
	({
		id,
		createdAt: 1,
		activePaneId: panes[0]?.id ?? null,
		layout:
			panes.length === 1
				? { type: "pane", paneId: panes[0]?.id }
				: {
						type: "split",
						id: `${id}-split`,
						direction: "horizontal",
						first: { type: "pane", paneId: panes[0]?.id },
						second: { type: "pane", paneId: panes[1]?.id },
					},
		panes: Object.fromEntries(panes.map((pane) => [pane.id, pane])),
	}) as unknown as Tab<PaneViewerData>;
const layout = (
	...tabs: Tab<PaneViewerData>[]
): WorkspaceState<PaneViewerData> => ({
	version: 1,
	tabs,
	activeTabId: tabs[0]?.id ?? null,
});

describe("withIncognitoPanes", () => {
	const inMemory = layout(
		tab("files", browser("a")),
		tab("incognito", browser("i1", true)),
		tab("split", browser("b"), browser("i2", true)),
	);

	it("puts back every incognito pane of an unchanged saved layout, in place", () => {
		const saved = withoutIncognitoPanes(inMemory);
		expect(withIncognitoPanes(saved, inMemory).tabs).toEqual(inMemory.tabs);
	});

	it("keeps an incognito tab after its neighbour, and leaves out one in a tab changed since", () => {
		const saved = layout(
			tab("new", browser("n")),
			tab("files", browser("a")),
			tab("split", browser("c")),
		);
		const merged = withIncognitoPanes(saved, inMemory);
		expect(merged.tabs.map((entry) => entry.id)).toEqual([
			"new",
			"files",
			"incognito",
			"split",
		]);
		expect(Object.keys(merged.tabs[3]?.panes ?? {})).toEqual(["c"]);
	});

	it("returns the saved layout itself when there is nothing to put back", () => {
		const saved = layout(tab("files", browser("a")));
		expect(withIncognitoPanes(saved, saved)).toBe(saved);
	});
});

describe("releaseIncognitoPanes", () => {
	it("hands back a deleted workspace's held incognito panes once", () => {
		holdIncognitoPanes("ws-x:paneLayout", layout(tab("t", browser("i", true))));
		holdIncognitoPanes("ws-y:paneLayout", layout(tab("u", browser("j", true))));
		expect(releaseIncognitoPanes("ws-x")).toEqual(["i"]);
		expect(releaseIncognitoPanes("ws-x")).toEqual([]);
		expect(releaseIncognitoPanes("ws-y")).toEqual(["j"]);
	});
});
