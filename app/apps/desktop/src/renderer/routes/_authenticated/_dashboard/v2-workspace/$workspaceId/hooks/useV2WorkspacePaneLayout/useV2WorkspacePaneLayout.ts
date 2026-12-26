import { createWorkspaceStore, type WorkspaceState } from "@organon/panes";
import { eq } from "@tanstack/db";
import { useLiveQuery } from "@tanstack/react-db";
import { useEffect, useMemo, useRef } from "react";
import { browserRuntimeRegistry } from "renderer/routes/_authenticated/_dashboard/v2-workspace/$workspaceId/hooks/usePaneRegistry/components/BrowserPane/browserRuntimeRegistry";
import { useWorkspace } from "renderer/routes/_authenticated/_dashboard/v2-workspace/providers/WorkspaceProvider";
import { useCollections } from "renderer/routes/_authenticated/providers/CollectionsProvider";
import {
	isPaneInMountedLayouts,
	type PaneLayoutSlot,
	registerV2PaneLayoutStore,
} from "renderer/stores/v2-pane-layout-stores";
import {
	applyRememberedV2PaneSelection,
	rememberV2PaneSelection,
} from "renderer/stores/v2-pane-selection";
import type { PaneViewerData } from "../../types";
import { getPaneKey } from "../../utils/getPaneKey";
import { placeInTabs } from "./utils/placeInTabs";
import {
	getSharedPaneLayoutSnapshot,
	preserveLocalPaneSelection,
} from "./utils/preserveLocalPaneSelection";
import {
	removedIncognitoPaneIds,
	withoutIncognitoPanes,
	withoutRetiredPanes,
} from "./utils/withoutIncognitoPanes";

/** Matches the browser lifecycle's grace for a pane that moves between layouts. */
const INCOGNITO_DESTROY_DELAY_MS = 500;

const EMPTY_STATE: WorkspaceState<PaneViewerData> = {
	version: 1,
	tabs: [],
	activeTabId: null,
};

function getSnapshot(state: WorkspaceState<PaneViewerData>): string {
	return getSharedPaneLayoutSnapshot(state);
}

export function useV2WorkspacePaneLayout({
	slot = "paneLayout",
}: {
	slot?: PaneLayoutSlot;
} = {}) {
	const { workspace } = useWorkspace();
	const workspaceId = workspace.id;
	const selectionKey =
		slot === "paneLayout" ? workspaceId : `${workspaceId}:${slot}`;
	const collections = useCollections();
	// Keep the volatile pane store scoped to the route workspace. During fast
	// workspace switches, live queries can briefly return stale rows; sharing
	// the same store across that boundary lets panes from one worktree render
	// and persist under another.
	//
	// Seed the store synchronously from the collection row (keyed by this
	// workspace's id, so it can't serve a stale neighbor) instead of starting
	// empty: an empty initial state blanks the whole tab bar for the first
	// paint after every workspace switch, flashing its contents in one
	// effect-cycle late.
	const workspaceRuntime = useMemo(() => {
		const persistedLayout = withoutRetiredPanes(
			(collections.v2WorkspaceLocalState.get(workspaceId)?.[slot] as
				| WorkspaceState<PaneViewerData>
				| undefined) ?? EMPTY_STATE,
		);
		const seededLayout = applyRememberedV2PaneSelection(
			selectionKey,
			persistedLayout,
		);
		return {
			workspaceId,
			seededSnapshot: getSnapshot(seededLayout),
			store: createWorkspaceStore<PaneViewerData>({
				initialState: seededLayout,
				getPaneKey,
				...(slot === "rightPaneLayout" ? { placePane: placeInTabs } : {}),
			}),
		};
	}, [collections, workspaceId, slot, selectionKey]);
	const { store } = workspaceRuntime;
	const syncStateRef = useRef({
		workspaceId,
		lastSyncedSnapshot: workspaceRuntime.seededSnapshot,
	});

	const { data: localWorkspaceRows = [], isReady: isLayoutReady } =
		useLiveQuery(
			(query) =>
				query
					.from({ v2WorkspaceLocalState: collections.v2WorkspaceLocalState })
					.where(({ v2WorkspaceLocalState }) =>
						eq(v2WorkspaceLocalState.workspaceId, workspaceId),
					),
			[collections, workspaceId],
		);
	const localWorkspaceState =
		localWorkspaceRows.find((row) => row.workspaceId === workspaceId) ?? null;

	const persistedPaneLayout = useMemo(
		() =>
			localWorkspaceState?.workspaceId === workspaceId
				? withoutRetiredPanes(
						(localWorkspaceState[slot] as
							| WorkspaceState<PaneViewerData>
							| undefined) ?? EMPTY_STATE,
					)
				: EMPTY_STATE,
		[localWorkspaceState, workspaceId, slot],
	);

	useEffect(() => {
		syncStateRef.current = {
			workspaceId: workspaceRuntime.workspaceId,
			lastSyncedSnapshot: workspaceRuntime.seededSnapshot,
		};
	}, [workspaceRuntime]);

	useEffect(() => {
		// Wait for the live query to settle for the current workspace before
		// syncing: right after a switch it can still be resolving, in which
		// case `persistedPaneLayout` falls back to EMPTY_STATE — applying that
		// would blank the store that was just seeded synchronously above,
		// reintroducing the flash this seeding was meant to fix.
		if (!isLayoutReady) return;

		const nextSnapshot = getSnapshot(persistedPaneLayout);
		if (nextSnapshot === syncStateRef.current.lastSyncedSnapshot) {
			return;
		}

		syncStateRef.current.lastSyncedSnapshot = nextSnapshot;
		store
			.getState()
			.replaceState((current) =>
				preserveLocalPaneSelection(current, persistedPaneLayout),
			);
	}, [persistedPaneLayout, store, isLayoutReady]);

	useEffect(
		() => registerV2PaneLayoutStore(workspaceId, slot, store),
		[store, workspaceId, slot],
	);

	useEffect(() => {
		const unsubscribe = store.subscribe((nextStore, previousStore) => {
			const nextWorkspaceState: WorkspaceState<PaneViewerData> = {
				version: nextStore.version,
				tabs: nextStore.tabs,
				activeTabId: nextStore.activeTabId,
			};
			for (const paneId of removedIncognitoPaneIds(
				previousStore,
				nextWorkspaceState,
			)) {
				setTimeout(() => {
					if (!isPaneInMountedLayouts(paneId)) {
						browserRuntimeRegistry.destroy(paneId);
					}
				}, INCOGNITO_DESTROY_DELAY_MS);
			}
			rememberV2PaneSelection(selectionKey, nextWorkspaceState);
			const savedState = withoutIncognitoPanes(nextWorkspaceState);
			const nextSnapshot = getSnapshot(savedState);
			if (nextSnapshot === syncStateRef.current.lastSyncedSnapshot) {
				return;
			}

			if (!collections.v2WorkspaceLocalState.get(workspaceId)) {
				return;
			}

			collections.v2WorkspaceLocalState.update(workspaceId, (draft) => {
				draft[slot] = savedState;
			});
			syncStateRef.current.lastSyncedSnapshot = nextSnapshot;
		});

		return () => {
			unsubscribe();
		};
	}, [collections, store, workspaceId, slot, selectionKey]);

	return { store, isLayoutReady, hasRow: localWorkspaceState != null };
}
