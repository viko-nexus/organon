import { randomUUID } from "node:crypto";
import { realpath, rm } from "node:fs/promises";
import { isAbsolute } from "node:path";
import { TRPCError } from "@trpc/server";
import {
	getLiveProjectAtPath,
	getProjectAtPathIncludingDeleted,
} from "../../../projects/local-project-store";
import { restoreProject } from "../../../projects/project-deletion";
import type { HostServiceContext } from "../../../types";
import { updateLocalWorkspace } from "../../../workspaces/local-workspace-store";
import { rethrowEnvironmentalGitError } from "../git/utils/classify-git-error";
import {
	requireLocalProject,
	requireProjectRepoPath,
} from "../workspace-creation/shared/local-project";
import {
	listLiveLocalWorkspaces,
	requireCheckedOutBranch,
} from "./utils/create-local-workspace";
import { persistLocalProject } from "./utils/persist-project";
import {
	adoptLocalRepo,
	cloneRepoInto,
	cloneTemplateInto,
	createEmptyFolder,
	initEmptyRepo,
	initLocalRepoInPlace,
	type ResolvedRepo,
	tryRevParseGitRoot,
	validateDirectoryPath,
} from "./utils/resolve-repo";

function dirNameForEmpty(name: string): string {
	const slug = name
		.trim()
		.replace(/[^a-zA-Z0-9._-]+/g, "-")
		.replace(/^-+|-+$/g, "");
	if (!slug) {
		throw new TRPCError({
			code: "BAD_REQUEST",
			message: "Project name must produce a non-empty directory name",
		});
	}
	return slug;
}

async function classifyGitFailure<T>(work: Promise<T>): Promise<T> {
	try {
		return await work;
	} catch (err) {
		rethrowEnvironmentalGitError(err);
		throw err;
	}
}

export interface CreateResult {
	projectId: string;
	repoPath: string;
	/** False when an existing local project row for the same repo path was
	 * reused instead of inserting a new one (importLocal only). Callers use
	 * this to skip side effects that would clobber user customizations. */
	created: boolean;
}

/**
 * Create-project saga — fully local, the cloud is never involved:
 *
 *   1. Local file ops (handled by the caller — clone / mkdir / etc.)
 *   2. Local DB project row (host-minted UUID)
 *
 * A project starts with zero workspaces; the user creates a local or
 * worktree workspace when they open it. A failure in step 2 unwinds the
 * file ops when the caller asked for that.
 */
async function persistFromResolved(
	ctx: HostServiceContext,
	args: {
		name: string;
		resolved: ResolvedRepo;
		cleanupRepoPathOnFailure: boolean;
	},
): Promise<CreateResult> {
	const projectId = randomUUID();
	try {
		persistLocalProject(ctx, projectId, args.resolved, { name: args.name });
	} catch (err) {
		if (args.cleanupRepoPathOnFailure) {
			try {
				await rm(args.resolved.repoPath, { recursive: true, force: true });
			} catch (cleanupErr) {
				console.warn("[project.create] repo dir cleanup failed", {
					repoPath: args.resolved.repoPath,
					cleanupErr,
				});
			}
		}
		throw err;
	}
	return { projectId, repoPath: args.resolved.repoPath, created: true };
}

export async function createFromClone(
	ctx: HostServiceContext,
	args: { name: string; parentDir: string; url: string; signal?: AbortSignal },
): Promise<CreateResult> {
	const resolved = await cloneRepoInto(
		args.url,
		args.parentDir,
		ctx.credentials,
		args.signal,
	);
	return persistFromResolved(ctx, {
		name: args.name,
		resolved,
		cleanupRepoPathOnFailure: true,
	});
}

/**
 * Resolve an existing repo, or — when `initIfNeeded` and the folder isn't a git
 * repo yet — `git init` it in place first. The init branch only runs after the
 * UI has confirmed intent with the user.
 */
async function resolveOrInitLocalRepo(
	repoPath: string,
	initIfNeeded: boolean,
): Promise<ResolvedRepo> {
	if (!initIfNeeded) return adoptLocalRepo(repoPath);
	const root = await tryRevParseGitRoot(repoPath);
	return root ? adoptLocalRepo(root) : initLocalRepoInPlace(repoPath);
}

export async function createFromImportLocal(
	ctx: HostServiceContext,
	args: { name: string; repoPath: string; initIfNeeded?: boolean },
): Promise<CreateResult> {
	const resolved = await resolveOrInitLocalRepo(
		args.repoPath,
		args.initIfNeeded ?? false,
	);
	return persistExistingFolder(ctx, args.name, resolved);
}

/**
 * Folder mode (phase 12): open a folder as it is, the way VS Code does. A
 * git repository is adopted as an import adopts it; any other folder becomes
 * a project without git, and `git init` stays a separate action.
 */
export async function createFromFolder(
	ctx: HostServiceContext,
	args: { name: string; path: string },
): Promise<CreateResult> {
	requireProjectFolderPath(args.path);
	validateDirectoryPath(args.path, "Path");
	const root = await tryRevParseGitRoot(args.path);
	const resolved: ResolvedRepo = root
		? await adoptLocalRepo(root)
		: { repoPath: await realpath(args.path), remoteName: null, parsed: null };
	return persistExistingFolder(ctx, args.name, resolved);
}

// Inside `.git` git reports "not a work tree", which would read as a plain
// folder and register the repository's internals as a project.
function requireProjectFolderPath(path: string): void {
	if (!isAbsolute(path)) {
		throw new TRPCError({
			code: "BAD_REQUEST",
			message: `Path must be absolute: ${path}`,
		});
	}
	if (path.split(/[\\/]/).includes(".git")) {
		throw new TRPCError({
			code: "BAD_REQUEST",
			message: `Choose the project folder, not a path inside .git: ${path}`,
		});
	}
}

/**
 * Importing a folder that is already a project on this device returns the
 * existing project instead of minting a duplicate row. Deliberately leaves
 * the row untouched (no rename, no repo-field refresh) — the user may have
 * customized it in v2. A live row wins over a deleted one; a deleted one is
 * restored.
 */
async function persistExistingFolder(
	ctx: HostServiceContext,
	name: string,
	resolved: ResolvedRepo,
): Promise<CreateResult> {
	const existing =
		getLiveProjectAtPath(ctx.db, resolved.repoPath) ??
		getProjectAtPathIncludingDeleted(ctx.db, resolved.repoPath);
	if (existing) {
		restoreProject(ctx, existing.id);
		return {
			projectId: existing.id,
			repoPath: resolved.repoPath,
			created: false,
		};
	}

	return persistFromResolved(ctx, {
		name,
		resolved,
		// User pointed us at an existing folder; never rm it.
		cleanupRepoPathOnFailure: false,
	});
}

/**
 * Empty mode: mkdir + git init + initial commit, then run the saga; with
 * `initGit: false`, mkdir only (phase 12). The project lives local-only — no
 * GitHub remote until first push.
 */
export async function createFromEmpty(
	ctx: HostServiceContext,
	args: { name: string; parentDir: string; initGit?: boolean },
): Promise<CreateResult> {
	const dirName = dirNameForEmpty(args.name);
	const resolved =
		args.initGit === false
			? await createEmptyFolder(args.parentDir, dirName)
			: await classifyGitFailure(initEmptyRepo(args.parentDir, dirName));
	return persistFromResolved(ctx, {
		name: args.name,
		resolved,
		cleanupRepoPathOnFailure: true,
	});
}

/**
 * Template mode: clone the template repo, strip history, re-init, then
 * run the saga. Like empty, the project lives local-only — no GitHub
 * remote until first push.
 */
export async function createFromTemplate(
	ctx: HostServiceContext,
	args: { name: string; parentDir: string; url: string },
): Promise<CreateResult> {
	const resolved = await classifyGitFailure(
		cloneTemplateInto(
			args.url,
			args.parentDir,
			dirNameForEmpty(args.name),
			ctx.credentials,
		),
	);
	return persistFromResolved(ctx, {
		name: args.name,
		resolved,
		cleanupRepoPathOnFailure: true,
	});
}

/**
 * "Initialize git" on a project opened as a plain folder (phase 12): `git
 * init` with an empty first commit, or adopt a repository made in the folder
 * outside Organon. Its local workspaces then get the checked-out branch.
 */
export async function initializeProjectGit(
	ctx: HostServiceContext,
	projectId: string,
): Promise<{ branch: string }> {
	const repoPath = requireProjectRepoPath(requireLocalProject(ctx, projectId));
	const root = await tryRevParseGitRoot(repoPath);
	if (root !== null && root !== (await realpath(repoPath))) {
		throw new TRPCError({
			code: "CONFLICT",
			message: `This folder is inside the git repository at ${root}.`,
		});
	}
	await classifyGitFailure(initLocalRepoInPlace(repoPath));
	const branch = await requireCheckedOutBranch(ctx, repoPath);
	for (const workspace of listLiveLocalWorkspaces(ctx, projectId)) {
		if (workspace.branch === null) {
			updateLocalWorkspace(ctx, workspace.id, { branch });
		}
	}
	return { branch };
}
