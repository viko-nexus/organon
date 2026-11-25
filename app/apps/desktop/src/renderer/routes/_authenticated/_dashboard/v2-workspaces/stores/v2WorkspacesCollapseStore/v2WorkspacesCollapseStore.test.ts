import { beforeEach, expect, test } from "bun:test";
import {
	areAllSectionsCollapsed,
	isPersistedSectionKey,
	useV2WorkspacesCollapseStore,
} from "./v2WorkspacesCollapseStore";

const store = useV2WorkspacesCollapseStore;

beforeEach(() => {
	store.setState({ sessionCollapsed: new Set(), sectionKeys: [] });
});

test("a project, host or creator section collapses for the session; a status section is persisted elsewhere", () => {
	expect(isPersistedSectionKey("status:working")).toBe(true);
	expect(isPersistedSectionKey("project:abc")).toBe(false);
});

test("toggle flips one section and leaves the others", () => {
	store.getState().toggle("project:a");
	store.getState().toggle("project:b");
	store.getState().toggle("project:a");
	expect([...store.getState().sessionCollapsed]).toEqual(["project:b"]);
});

test("collapsing all sets every listed session section, and expanding clears them", () => {
	store.getState().toggle("project:old");
	store.getState().setSessionCollapsed(["project:a", "project:b"], true);
	expect([...store.getState().sessionCollapsed].sort()).toEqual([
		"project:a",
		"project:b",
		"project:old",
	]);

	store.getState().setSessionCollapsed(["project:a", "project:old"], false);
	expect([...store.getState().sessionCollapsed]).toEqual(["project:b"]);
});

test("all sections count as collapsed only when there is at least one and each is collapsed", () => {
	const collapsed = new Set(["project:a", "status:done"]);
	const isCollapsed = (key: string) => collapsed.has(key);
	expect(areAllSectionsCollapsed([], isCollapsed)).toBe(false);
	expect(
		areAllSectionsCollapsed(["project:a", "status:done"], isCollapsed),
	).toBe(true);
	expect(areAllSectionsCollapsed(["project:a", "project:b"], isCollapsed)).toBe(
		false,
	);
});
