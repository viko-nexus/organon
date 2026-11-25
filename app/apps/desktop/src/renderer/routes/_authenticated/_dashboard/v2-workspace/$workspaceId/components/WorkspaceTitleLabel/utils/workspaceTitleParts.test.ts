import { expect, test } from "bun:test";
import { workspaceTitleParts } from "./workspaceTitleParts";

test("names the project, the workspace and its branch", () => {
	expect(
		workspaceTitleParts({
			projectName: "nebengdong",
			workspaceName: "Development",
			branch: "update-sample-designs",
		}),
	).toEqual({
		project: "nebengdong",
		workspace: "Development",
		branch: "update-sample-designs",
	});
});

test("leaves out a branch that only repeats the workspace name", () => {
	expect(
		workspaceTitleParts({
			projectName: "infra",
			workspaceName: "main",
			branch: "main",
		}).branch,
	).toBeNull();
});

test("a session has no project", () => {
	expect(
		workspaceTitleParts({
			projectName: null,
			workspaceName: "General Chat",
			branch: null,
		}),
	).toEqual({ project: null, workspace: "General Chat", branch: null });
});
