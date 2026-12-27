import { afterEach, expect, mock, test } from "bun:test";
import type { WorkspaceState } from "@organon/panes";
import type { PaneViewerData } from "../../../types";

type Row = {
	workspaceId: string;
	paneLayout: WorkspaceState<PaneViewerData>;
	rightPaneLayout: WorkspaceState<PaneViewerData>;
};
const empty = (): WorkspaceState<PaneViewerData> => ({
	version: 1,
	tabs: [],
	activeTabId: null,
});
const rows = new Map<string, Row>();
const reset = () => {
	for (const id of ["ws-1", "ws-2"]) {
		rows.set(id, {
			workspaceId: id,
			paneLayout: empty(),
			rightPaneLayout: empty(),
		});
	}
};
reset();
let workspaceId = "ws-1";
const destroyed: string[] = [];
const collections = {
	v2WorkspaceLocalState: {
		get: (id: string) => rows.get(id),
		update: (id: string, edit: (draft: Row) => void) => {
			const row = rows.get(id);
			if (!row) return;
			const draft = structuredClone(row);
			edit(draft);
			rows.set(id, draft);
		},
	},
};

mock.module(
	"renderer/routes/_authenticated/_dashboard/v2-workspace/providers/WorkspaceProvider",
	() => ({ useWorkspace: () => ({ workspace: { id: workspaceId } }) }),
);
mock.module(
	"renderer/routes/_authenticated/providers/CollectionsProvider",
	() => ({
		useCollections: () => collections,
	}),
);
mock.module("@tanstack/react-db", () => ({
	useLiveQuery: () => ({ data: [rows.get(workspaceId)], isReady: true }),
}));
mock.module(
	"renderer/routes/_authenticated/_dashboard/v2-workspace/$workspaceId/hooks/usePaneRegistry/components/BrowserPane/browserRuntimeRegistry",
	() => ({
		browserRuntimeRegistry: {
			destroy: (paneId: string) => destroyed.push(paneId),
		},
	}),
);

const { act, cleanup, renderHook } = await import("@testing-library/react");
const { useV2WorkspacePaneLayout } = await import(
	"../useV2WorkspacePaneLayout"
);
const { releaseIncognitoPanes } = await import(
	"../utils/withoutIncognitoPanes"
);

const settle = () =>
	act(() => new Promise<void>((resolve) => setTimeout(resolve, 600)));
const paneIds = (state: WorkspaceState<PaneViewerData>) =>
	state.tabs.flatMap((tab) => Object.keys(tab.panes));

afterEach(() => {
	cleanup();
	releaseIncognitoPanes("ws-1");
	reset();
	workspaceId = "ws-1";
	destroyed.length = 0;
});

function openIncognito() {
	const view = renderHook(() => useV2WorkspacePaneLayout());
	act(() => {
		view.result.current.store.getState().addTab({
			panes: [
				{
					kind: "browser",
					data: { url: "http://127.0.0.1:9/", incognito: true },
				},
			],
		});
	});
	const [paneId] = paneIds(view.result.current.store.getState());
	if (!paneId) throw new Error("no incognito pane");
	return { view, paneId };
}

test("an incognito tab stays in its workspace across a switch away and back", async () => {
	const { view, paneId } = openIncognito();
	workspaceId = "ws-2";
	view.rerender();
	await settle();
	workspaceId = "ws-1";
	view.rerender();
	await settle();

	expect(paneIds(view.result.current.store.getState())).toEqual([paneId]);
	expect(destroyed).toEqual([]);
	// It stays in memory only.
	expect(rows.get("ws-1")?.paneLayout.tabs).toEqual([]);
});

test("an incognito tab survives an outside edit of its saved layout", async () => {
	const { view, paneId } = openIncognito();
	const row = rows.get("ws-1");
	if (!row) throw new Error("no row");
	const outside = structuredClone(row);
	outside.paneLayout = {
		version: 1,
		tabs: [
			{
				id: "tab-files",
				createdAt: 1,
				activePaneId: "pane-files",
				layout: { type: "pane", paneId: "pane-files" },
				panes: {
					"pane-files": {
						id: "pane-files",
						kind: "browser",
						data: { url: "http://127.0.0.1:8/" },
					},
				},
			},
		],
		activeTabId: "tab-files",
	} as unknown as WorkspaceState<PaneViewerData>;
	rows.set("ws-1", outside);
	view.rerender();
	await settle();

	expect(paneIds(view.result.current.store.getState()).sort()).toEqual(
		[paneId, "pane-files"].sort(),
	);
	expect(destroyed).toEqual([]);
});

test("closing the incognito tab destroys its page, also after a switch", async () => {
	const { view, paneId } = openIncognito();
	workspaceId = "ws-2";
	view.rerender();
	workspaceId = "ws-1";
	view.rerender();
	act(() => {
		const state = view.result.current.store.getState();
		const tab = state.tabs.find((entry) => entry.panes[paneId]);
		if (tab) state.removeTab(tab.id);
	});
	await settle();

	expect(destroyed).toEqual([paneId]);
	workspaceId = "ws-2";
	view.rerender();
	workspaceId = "ws-1";
	view.rerender();
	expect(paneIds(view.result.current.store.getState())).toEqual([]);
});
