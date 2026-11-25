import { expect, test } from "bun:test";
import type { DashboardSidebarProjectChild } from "../../types";
import {
	projectIdOfWorkspace,
	revealKeyOfFolder,
	revealKeyOfProject,
	revealsCollapsed,
} from "./revealActiveWorkspace";

const workspace = (id: string) =>
	({ type: "workspace", workspace: { id } }) as DashboardSidebarProjectChild;
const section = (ids: string[]) =>
	({
		type: "section",
		section: { workspaces: ids.map((id) => ({ id })) },
	}) as unknown as DashboardSidebarProjectChild;

const projects = [
	{ id: "bali", children: [workspace("ws-bali")] },
	{ id: "nebeng", children: [workspace("ws-main"), section(["ws-dev"])] },
];

test("finds the project that holds the open workspace, in a section too", () => {
	expect(projectIdOfWorkspace(projects, "ws-dev")).toBe("nebeng");
	expect(projectIdOfWorkspace(projects, "ws-bali")).toBe("bali");
	expect(projectIdOfWorkspace(projects, "missing")).toBeNull();
	expect(projectIdOfWorkspace(projects, null)).toBeNull();
});

test("a collapsed row on the way to the open workspace opens until it is closed again", () => {
	const dismissed = new Set([revealKeyOfFolder("/p/doa-sas")]);
	expect(
		revealsCollapsed(true, true, revealKeyOfFolder("/p/viko"), dismissed),
	).toBe(true);
	// Closed again by hand while that workspace is open.
	expect(
		revealsCollapsed(true, true, revealKeyOfFolder("/p/doa-sas"), dismissed),
	).toBe(false);
	// Already open, or not on the way: nothing to reveal.
	expect(
		revealsCollapsed(false, true, revealKeyOfProject("a"), dismissed),
	).toBe(false);
	expect(
		revealsCollapsed(true, false, revealKeyOfProject("a"), dismissed),
	).toBe(false);
});
