import { describe, expect, test } from "bun:test";
import { execFileSync } from "node:child_process";
import { chmodSync, mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { TRPCError } from "@trpc/server";
import { projects } from "../db/schema";
import type { HostServiceContext } from "../types";
import { createCallerFactory, publicProcedure, router } from "./index";
import { rethrowEnvironmentalGitError } from "./router/git/utils/classify-git-error";
import { createTestDb } from "./router/pull-requests/shared/test-db";
import { requireProjectRepoPath } from "./router/workspace-creation/shared/local-project";
import { resolveGithubRepo } from "./router/workspace-creation/shared/project-helpers";

const missingRepoPath = "/nonexistent/organon-test/acme-web";

const testRouter = router({
	gitInit: publicProcedure.mutation(() => {
		rethrowEnvironmentalGitError(
			new Error(
				"xcode-select: note: No developer tools were found, requesting install.\n",
			),
		);
	}),
	branches: publicProcedure.query(() =>
		requireProjectRepoPath({ repoPath: missingRepoPath } as Parameters<
			typeof requireProjectRepoPath
		>[0]),
	),
});

describe("tRPC error formatter", () => {
	test("sends a missing project folder to the client as data.projectDirMissing", async () => {
		const caller = createCallerFactory(testRouter)(
			{} as unknown as HostServiceContext,
		);
		const error = await caller.branches().then(
			() => {
				throw new Error("expected the call to fail");
			},
			(err: TRPCError) => err,
		);
		const shape = testRouter._def._config.errorFormatter({
			shape: {
				message: error.message,
				code: -32004,
				data: { code: "NOT_FOUND", httpStatus: 404, path: "branches" },
			},
			error,
			type: "query",
			path: "branches",
			input: undefined,
			ctx: undefined,
		});
		expect(error.code).toBe("NOT_FOUND");
		expect(shape.data.projectDirMissing).toEqual({
			kind: "PROJECT_DIR_MISSING",
			repoPath: missingRepoPath,
		});
	});

	test("sends a classified git environment failure as data.gitEnvironment", async () => {
		const caller = createCallerFactory(testRouter)(
			{} as unknown as HostServiceContext,
		);
		const error = await caller.gitInit().then(
			() => {
				throw new Error("expected the call to fail");
			},
			(err: TRPCError) => err,
		);
		expect(error).toBeInstanceOf(TRPCError);
		const shape = testRouter._def._config.errorFormatter({
			shape: {
				message: error.message,
				code: -32012,
				data: {
					code: "PRECONDITION_FAILED",
					httpStatus: 412,
					path: "gitInit",
				},
			},
			error,
			type: "mutation",
			path: "gitInit",
			input: undefined,
			ctx: undefined,
		});
		expect(shape.data.gitEnvironment).toEqual({
			kind: "GIT_ENVIRONMENT",
			reason: "COMMAND_LINE_TOOLS_MISSING",
		});
	});

	test("sends a project without a GitHub repository as data.githubRepoUnavailable", async () => {
		const scratch = mkdtempSync(join(tmpdir(), "organon-no-github-"));
		const plain = join(scratch, "plain");
		const repo = join(scratch, "repo");
		// A folder this process may not open, and one that is gone: real errors.
		const blocked = join(scratch, "blocked");
		const deleted = join(scratch, "deleted");
		execFileSync("mkdir", ["-p", plain, repo, blocked]);
		execFileSync("git", ["init", "-q"], { cwd: repo });
		chmodSync(blocked, 0o000);
		const db = createTestDb();
		for (const [id, repoPath] of [
			["plain", plain],
			["repo", repo],
			["blocked", blocked],
			["deleted", deleted],
		]) {
			db.insert(projects).values({ id, name: id, repoPath }).run();
		}
		const ctx = { db } as unknown as HostServiceContext;
		const repoRouter = router({
			resolve: publicProcedure
				.input((value) => value as string)
				.query(({ input }) => resolveGithubRepo(ctx, input)),
		});
		const caller = createCallerFactory(repoRouter)(ctx);
		const shapeOf = async (projectId: string) => {
			const error = await caller.resolve(projectId).then(
				() => {
					throw new Error("expected the call to fail");
				},
				(err: TRPCError) => err,
			);
			return repoRouter._def._config.errorFormatter({
				shape: {
					message: error.message,
					code: -32600,
					data: { code: "BAD_REQUEST", httpStatus: 400, path: "resolve" },
				},
				error,
				type: "query",
				path: "resolve",
				input: projectId,
				ctx: undefined,
			});
		};
		const plainShape = await shapeOf("plain");
		expect(plainShape.message).toStartWith(
			"Failed to inspect git repository at",
		);
		expect(plainShape.data.githubRepoUnavailable).toEqual({
			kind: "NOT_A_GIT_REPOSITORY",
			projectId: "plain",
		});
		expect((await shapeOf("repo")).data.githubRepoUnavailable).toEqual({
			kind: "NO_GITHUB_REMOTE",
			projectId: "repo",
		});
		try {
			for (const id of ["blocked", "deleted"]) {
				const shape = await shapeOf(id);
				expect(shape.message).toStartWith(
					"Failed to inspect git repository at",
				);
				expect(shape.data.githubRepoUnavailable).toBeUndefined();
			}
		} finally {
			chmodSync(blocked, 0o755);
		}
	});
});
