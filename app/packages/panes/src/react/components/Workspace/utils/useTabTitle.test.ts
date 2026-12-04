import { describe, expect, it } from "bun:test";
import type { Pane, Tab } from "../../../../types";
import type { PaneRegistry } from "../../../types";
import { resolveLiveTabTitle } from "./useTabTitle";

const registry: PaneRegistry<null> = {
	terminal: {
		renderPane: () => null,
		getTitle: () => "Terminal",
		liveTitleInTooltip: true,
	},
	chat: {
		renderPane: () => null,
		getTitle: () => "Chat",
	},
	files: {
		renderPane: () => null,
		getTitle: () => "a.txt",
		getDisplayTitle: () => "Files",
	},
};

function tab(kind: string, overrides: Partial<Pane<null>> = {}): Tab<null> {
	const pane: Pane<null> = { id: "p1", kind, data: null, ...overrides };
	return {
		id: "t1",
		createdAt: 0,
		activePaneId: pane.id,
		layout: { type: "pane", paneId: pane.id },
		panes: { [pane.id]: pane },
	};
}

describe("resolveLiveTabTitle", () => {
	it("keeps a terminal tab labelled Terminal and moves its live title to the tooltip", () => {
		const t = tab("terminal");
		expect(
			resolveLiveTabTitle(t, [t], registry, "eksa@mac: ~/Projects"),
		).toEqual({ title: "Terminal", tooltip: "eksa@mac: ~/Projects" });
	});

	it("keeps a user rename on a terminal tab", () => {
		const t = tab("terminal", { titleOverride: "Server" });
		expect(resolveLiveTabTitle(t, [t], registry, "npm run dev")).toEqual({
			title: "Server",
			tooltip: "npm run dev",
		});
	});

	it("still labels other kinds with their live title", () => {
		const t = tab("chat");
		expect(resolveLiveTabTitle(t, [t], registry, "Fix login")).toEqual({
			title: "Fix login",
			tooltip: "Fix login",
		});
	});

	it("puts a display title before renames and live titles", () => {
		const t = tab("files", { titleOverride: "notes" });
		expect(resolveLiveTabTitle(t, [t], registry, "live")).toEqual({
			title: "Files",
			tooltip: "Files",
		});
	});

	it("puts a pane rename before another kind's live title", () => {
		const t = tab("chat", { titleOverride: "Renamed" });
		expect(resolveLiveTabTitle(t, [t], registry, "Fix login").title).toBe(
			"Renamed",
		);
	});

	it("uses the label as tooltip when there is no live title", () => {
		const t = tab("terminal");
		expect(resolveLiveTabTitle(t, [t], registry, "  ")).toEqual({
			title: "Terminal",
			tooltip: "Terminal",
		});
	});
});
