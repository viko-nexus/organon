import { beforeEach, describe, expect, test } from "bun:test";
import { useSidebarSelectedFolderStore } from "./sidebar-selected-folder";

describe("useSidebarSelectedFolderStore", () => {
	beforeEach(() => useSidebarSelectedFolderStore.getState().clear());

	test("a click selects a folder, another folder takes over, a second click clears", () => {
		const { toggle } = useSidebarSelectedFolderStore.getState();
		toggle("/p/doa-sas");
		expect(useSidebarSelectedFolderStore.getState().folderKey).toBe(
			"/p/doa-sas",
		);
		toggle("/p/viko-nexus");
		expect(useSidebarSelectedFolderStore.getState().folderKey).toBe(
			"/p/viko-nexus",
		);
		toggle("/p/viko-nexus");
		expect(useSidebarSelectedFolderStore.getState().folderKey).toBeNull();
	});

	test("clear leaves no folder selected", () => {
		useSidebarSelectedFolderStore.getState().toggle("/p/doa-sas");
		useSidebarSelectedFolderStore.getState().clear();
		expect(useSidebarSelectedFolderStore.getState().folderKey).toBeNull();
	});
});
