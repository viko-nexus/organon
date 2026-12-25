import { describe, expect, test } from "bun:test";
import {
	readGithubRepoUnavailable,
	splitListErrors,
} from "./githubRepoUnavailable";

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

describe("splitListErrors", () => {
	const unavailable = (projectId: string) =>
		Object.assign(new Error("Failed to inspect git repository"), {
			data: {
				githubRepoUnavailable: { kind: "NOT_A_GIT_REPOSITORY", projectId },
			},
		});

	test("keeps a real error that comes after an unavailable project", () => {
		const real = new Error("GitHub rate limit");
		expect(
			splitListErrors([unavailable("p1"), real, unavailable("p2")]),
		).toEqual({
			repoUnavailable: { kind: "NOT_A_GIT_REPOSITORY", projectId: "p1" },
			error: real,
		});
	});

	test("has no error when every failure is an unavailable project", () => {
		expect(splitListErrors([unavailable("p1")]).error).toBeNull();
		expect(splitListErrors([])).toEqual({ repoUnavailable: null, error: null });
	});
});
