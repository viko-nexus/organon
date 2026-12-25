import { describe, expect, test } from "bun:test";
import { readGithubRepoUnavailable } from "./githubRepoUnavailable";

describe("readGithubRepoUnavailable", () => {
	test("reads the kind and project the host marked", () => {
		const error = Object.assign(new Error("Failed to inspect git repository"), {
			data: {
				githubRepoUnavailable: {
					kind: "NOT_A_GIT_REPOSITORY",
					projectId: "p1",
				},
			},
		});
		expect(readGithubRepoUnavailable(error)).toEqual({
			kind: "NOT_A_GIT_REPOSITORY",
			projectId: "p1",
		});
		expect(
			readGithubRepoUnavailable({
				data: {
					githubRepoUnavailable: { kind: "NO_GITHUB_REMOTE", projectId: "p2" },
				},
			}),
		).toEqual({ kind: "NO_GITHUB_REMOTE", projectId: "p2" });
	});

	test("ignores every other error", () => {
		expect(readGithubRepoUnavailable(new Error("boom"))).toBeNull();
		expect(readGithubRepoUnavailable(null)).toBeNull();
		expect(
			readGithubRepoUnavailable({ data: { githubRepoUnavailable: undefined } }),
		).toBeNull();
		expect(
			readGithubRepoUnavailable({
				data: { githubRepoUnavailable: { kind: "OTHER", projectId: "p" } },
			}),
		).toBeNull();
		expect(
			readGithubRepoUnavailable({
				data: { githubRepoUnavailable: { kind: "NO_GITHUB_REMOTE" } },
			}),
		).toBeNull();
	});
});
