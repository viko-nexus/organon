import { existsSync } from "node:fs";
import { join } from "node:path";
import { TRPCError } from "@trpc/server";
import { eq } from "drizzle-orm";
import { workspaces } from "../../../../db/schema";
import {
	getPathState,
	inaccessiblePathMessage,
} from "../../../../runtime/path-state";
import type { NotAGitRepositoryCause } from "../../../error-types";
import type { protectedProcedure } from "../../../index";

type ResolveContext = Parameters<
	Parameters<typeof protectedProcedure.query>[0]
>[0]["ctx"];

function findWorkspace(ctx: ResolveContext, workspaceId: string) {
	const workspace = ctx.db.query.workspaces
		.findFirst({ where: eq(workspaces.id, workspaceId) })
		.sync();
	if (!workspace?.worktreePath) {
		throw new TRPCError({
			code: "NOT_FOUND",
			message: "Workspace not found",
		});
	}
	// A worktree deleted outside the app is a routine lifecycle state, not a
	// bug — classify it here so simple-git's construct error can't escape any
	// git.* procedure as a reportable 500.
	const state = getPathState(workspace.worktreePath);
	if (state === "inaccessible") {
		throw new TRPCError({
			code: "FORBIDDEN",
			message: inaccessiblePathMessage(workspace.worktreePath),
		});
	}
	if (state === "missing") {
		throw new TRPCError({
			code: "NOT_FOUND",
			message: "Worktree no longer exists on disk",
			cause: { kind: "WORKTREE_MISSING", worktreePath: workspace.worktreePath },
		});
	}
	return workspace;
}

export function resolveWorktreePath(
	ctx: ResolveContext,
	workspaceId: string,
): string {
	return findWorkspace(ctx, workspaceId).worktreePath;
}

/**
 * `resolveWorktreePath` for a git operation. A workspace on a folder without
 * git (no branch, D-77) answers NOT_A_GIT_REPOSITORY instead of a raw git
 * failure; once the folder has a `.git`, git runs as usual.
 */
export function resolveGitWorktreePath(
	ctx: ResolveContext,
	workspaceId: string,
): string {
	const workspace = findWorkspace(ctx, workspaceId);
	if (
		workspace.branch === null &&
		!existsSync(join(workspace.worktreePath, ".git"))
	) {
		throw new TRPCError({
			code: "PRECONDITION_FAILED",
			message: "This folder is not a git repository.",
			cause: {
				kind: "NOT_A_GIT_REPOSITORY",
				worktreePath: workspace.worktreePath,
			} satisfies NotAGitRepositoryCause,
		});
	}
	return workspace.worktreePath;
}
