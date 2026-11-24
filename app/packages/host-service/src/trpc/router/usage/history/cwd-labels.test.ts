import { describe, expect, test } from "bun:test";
import { buildCwdLabels } from "./cwd-labels";

const projects = [
	{ id: "p1", repoPath: "/r/inventaset", name: "app-inventaset" },
	{ id: "p2", repoPath: "/r/chronicle", name: "chronicle-labs" },
	{ id: "p3", repoPath: "/r/wira", name: "wira-office" },
];

function labelFor(labels: ReturnType<typeof buildCwdLabels>, prefix: string) {
	const found = labels.filter((label) => label.prefix === prefix);
	return found.map(({ label, kind, group }) => ({ label, kind, group }));
}

describe("buildCwdLabels", () => {
	test("each project's main folder counts as its project, not as one shared 'local'", () => {
		const labels = buildCwdLabels(
			[
				{
					worktreePath: "/r/inventaset",
					name: "local",
					type: "local",
					projectId: "p1",
				},
				{
					worktreePath: "/r/chronicle",
					name: "local",
					type: "local",
					projectId: "p2",
				},
			],
			projects,
		);
		expect(labelFor(labels, "/r/inventaset")).toEqual([
			{ label: "app-inventaset", kind: "project", group: "app-inventaset" },
			{ label: "app-inventaset", kind: "project", group: "app-inventaset" },
		]);
		expect(labelFor(labels, "/r/chronicle")[0]?.label).toBe("chronicle-labs");
	});

	test("workspaces with one name in different projects keep their project in the label", () => {
		const labels = buildCwdLabels(
			[
				{
					worktreePath: "/w/a",
					name: "Development",
					type: "worktree",
					projectId: "p2",
				},
				{
					worktreePath: "/w/b",
					name: "Development",
					type: "worktree",
					projectId: "p3",
				},
				{
					worktreePath: "/w/c",
					name: "Data",
					type: "worktree",
					projectId: "p2",
				},
			],
			projects,
		);
		expect(labelFor(labels, "/w/a")[0]?.label).toBe(
			"Development · chronicle-labs",
		);
		expect(labelFor(labels, "/w/b")[0]?.label).toBe(
			"Development · wira-office",
		);
		expect(labelFor(labels, "/w/c")[0]).toEqual({
			label: "Data",
			kind: "workspace",
			group: "chronicle-labs",
		});
	});

	test("a workspace named like another project carries its own project", () => {
		const labels = buildCwdLabels(
			[
				{
					worktreePath: "/w/x",
					name: "wira-office",
					type: "worktree",
					projectId: "p2",
				},
			],
			projects,
		);
		expect(labelFor(labels, "/w/x")[0]?.label).toBe(
			"wira-office · chronicle-labs",
		);
	});

	test("a session workspace keeps its name and has no project", () => {
		const labels = buildCwdLabels(
			[
				{
					worktreePath: "/s/chat",
					name: "General Chat",
					type: "session",
					projectId: null,
				},
			],
			projects,
		);
		expect(labelFor(labels, "/s/chat")).toEqual([
			{ label: "General Chat", kind: "workspace", group: null },
		]);
	});
});
