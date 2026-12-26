import { describe, expect, it } from "bun:test";
import { createWorkspaceStore } from "@organon/panes";
import type { PaneViewerData } from "../../../../../../types";
import { openLinkInNewTab } from "./openLinkInNewTab";

function storeWithTabs() {
	const store = createWorkspaceStore<PaneViewerData>();
	for (const id of ["t1", "t2"]) {
		store.getState().addTab({
			id,
			panes: [
				{
					id: `p-${id}`,
					kind: "browser",
					data: { url: `https://example.com/${id}` } as PaneViewerData,
				},
			],
		});
	}
	store.getState().setActiveTab("t1");
	return store;
}

const urlsOf = (store: ReturnType<typeof storeWithTabs>) =>
	store
		.getState()
		.tabs.map(
			(tab) => (Object.values(tab.panes)[0]?.data as { url: string }).url,
		);

describe("openLinkInNewTab", () => {
	it("opens the link in a new browser tab right after its own, and shows it", () => {
		const store = storeWithTabs();

		openLinkInNewTab({
			store,
			tabId: "t1",
			url: "https://example.com/link",
			background: false,
		});

		expect(urlsOf(store)).toEqual([
			"https://example.com/t1",
			"https://example.com/link",
			"https://example.com/t2",
		]);
		const active = store.getState().tabs[1];
		expect(store.getState().activeTabId).toBe(active?.id);
		expect(Object.values(active?.panes ?? {})[0]?.kind).toBe("browser");
	});

	it("uses the pane id main named for the new tab", () => {
		const store = storeWithTabs();

		openLinkInNewTab({
			store,
			tabId: "t1",
			url: "https://example.com/link",
			background: false,
			paneId: "pane-from-main",
		});

		const opened = store.getState().tabs[1];
		expect(Object.keys(opened?.panes ?? {})).toEqual(["pane-from-main"]);
		expect(opened?.activePaneId).toBe("pane-from-main");
	});

	it("a background link leaves the current tab in front", () => {
		const store = storeWithTabs();

		openLinkInNewTab({
			store,
			tabId: "t1",
			url: "https://example.com/link",
			background: true,
		});

		expect(urlsOf(store)[1]).toBe("https://example.com/link");
		expect(store.getState().activeTabId).toBe("t1");
	});

	it("opens the same link twice as two tabs", () => {
		const store = storeWithTabs();
		const open = () =>
			openLinkInNewTab({
				store,
				tabId: "t1",
				url: "https://example.com/t2",
				background: false,
			});

		open();
		open();

		expect(store.getState().tabs).toHaveLength(4);
	});

	it("keeps links opened one after another from a tab in the order they were opened", () => {
		const store = storeWithTabs();
		for (const name of ["first", "second", "third"]) {
			openLinkInNewTab({
				store,
				tabId: "t1",
				url: `https://example.com/${name}`,
				background: true,
			});
		}

		expect(urlsOf(store)).toEqual([
			"https://example.com/t1",
			"https://example.com/first",
			"https://example.com/second",
			"https://example.com/third",
			"https://example.com/t2",
		]);
	});

	it("starts again right after the tab once its last opened tab is closed", () => {
		const store = storeWithTabs();
		const open = (name: string) =>
			openLinkInNewTab({
				store,
				tabId: "t1",
				url: `https://example.com/${name}`,
				background: true,
			});
		open("first");
		const first = store.getState().tabs[1]?.id ?? "";
		store.getState().removeTab(first);

		open("second");

		expect(urlsOf(store)).toEqual([
			"https://example.com/t1",
			"https://example.com/second",
			"https://example.com/t2",
		]);
	});

	it("keeps a link from an incognito tab in incognito", () => {
		const store = storeWithTabs();

		openLinkInNewTab({
			store,
			tabId: "t1",
			url: "https://example.com/private",
			background: false,
			incognito: true,
		});

		const opened = store
			.getState()
			.tabs.flatMap((tab) => Object.values(tab.panes))
			.find(
				(pane) =>
					(pane.data as { url: string }).url === "https://example.com/private",
			);
		expect(opened?.data).toEqual({
			url: "https://example.com/private",
			incognito: true,
		});
	});
});
