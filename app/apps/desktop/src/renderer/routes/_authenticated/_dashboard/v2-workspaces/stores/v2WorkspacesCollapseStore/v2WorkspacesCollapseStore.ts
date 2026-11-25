import { create } from "zustand";

/**
 * Status sections keep their collapse in the project-meta store, under a fixed
 * set of keys. Project, host and creator keys have no deletion path there, so
 * they collapse for the session only, in this store.
 */
export const isPersistedSectionKey = (collapseKey: string): boolean =>
	collapseKey.startsWith("status:");

/** True when there is a section and every one of them is collapsed. */
export function areAllSectionsCollapsed(
	collapseKeys: readonly string[],
	isCollapsed: (collapseKey: string) => boolean,
): boolean {
	return collapseKeys.length > 0 && collapseKeys.every(isCollapsed);
}

interface V2WorkspacesCollapseState {
	/** Project, host and creator sections collapsed this session. */
	sessionCollapsed: ReadonlySet<string>;
	/** The sections the Workspaces list shows now, for "Collapse all". */
	sectionKeys: readonly string[];
	toggle: (collapseKey: string) => void;
	setSessionCollapsed: (
		collapseKeys: readonly string[],
		collapsed: boolean,
	) => void;
	setSectionKeys: (collapseKeys: readonly string[]) => void;
}

/** In memory only: nothing here outlives the app session. */
export const useV2WorkspacesCollapseStore = create<V2WorkspacesCollapseState>()(
	(set) => ({
		sessionCollapsed: new Set(),
		sectionKeys: [],
		toggle: (collapseKey) =>
			set((state) => {
				const next = new Set(state.sessionCollapsed);
				if (next.has(collapseKey)) next.delete(collapseKey);
				else next.add(collapseKey);
				return { sessionCollapsed: next };
			}),
		setSessionCollapsed: (collapseKeys, collapsed) =>
			set((state) => {
				const next = new Set(state.sessionCollapsed);
				for (const key of collapseKeys) {
					if (collapsed) next.add(key);
					else next.delete(key);
				}
				return { sessionCollapsed: next };
			}),
		setSectionKeys: (collapseKeys) =>
			set((state) =>
				sameKeys(state.sectionKeys, collapseKeys)
					? state
					: { sectionKeys: [...collapseKeys] },
			),
	}),
);

const sameKeys = (a: readonly string[], b: readonly string[]): boolean =>
	a.length === b.length && a.every((key, index) => key === b[index]);
