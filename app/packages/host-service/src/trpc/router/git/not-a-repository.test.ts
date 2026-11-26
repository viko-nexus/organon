import { afterEach, expect, test } from "bun:test";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { simpleGit } from "simple-git";
import type { HostServiceContext } from "../../../types";
import { gitRouter } from "./git";

const roots: string[] = [];
afterEach(async () => {
	await Promise.all(
		roots.splice(0).map((root) => rm(root, { recursive: true, force: true })),
	);
});

test("a workspace on a folder without git answers NOT_A_GIT_REPOSITORY, until git init", async () => {
	const folder = await mkdtemp(join(tmpdir(), "plain-git-router-"));
	roots.push(folder);
	const caller = gitRouter.createCaller({
		isAuthenticated: true,
		db: {
			query: {
				workspaces: {
					findFirst: () => ({
						sync: () => ({ worktreePath: folder, branch: null }),
					}),
				},
			},
		},
		git: async (path: string) => simpleGit(path),
	} as unknown as HostServiceContext);

	const error = await caller
		.listBranches({ workspaceId: "plain" })
		.catch((err: unknown) => err);
	expect(error).toMatchObject({
		code: "PRECONDITION_FAILED",
		cause: { kind: "NOT_A_GIT_REPOSITORY", worktreePath: folder },
	});

	await simpleGit(folder).init();
	expect(await caller.listBranches({ workspaceId: "plain" })).toEqual({
		branches: [],
	});
});
