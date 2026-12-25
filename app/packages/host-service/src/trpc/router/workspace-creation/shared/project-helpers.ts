import { statSync } from "node:fs";
import { TRPCError } from "@trpc/server";
import { getLocalProject } from "../../../../projects/local-project-store";
import { createUserSimpleGit } from "../../../../runtime/git/simple-git";
import type { HostServiceContext } from "../../../../types";
import type {
	GithubRepoUnavailableCause,
	ProjectNotSetupCause,
} from "../../../error-types";
import { getGitHubRemotes } from "../../project/utils/git-remote";
import { tryRevParseGitRoot } from "../../project/utils/resolve-repo";

export function projectNotSetupError(projectId: string): TRPCError {
	return new TRPCError({
		code: "PRECONDITION_FAILED",
		message: "Project is not set up on this host",
		cause: {
			kind: "PROJECT_NOT_SETUP",
			projectId,
		} satisfies ProjectNotSetupCause,
	});
}

export interface ResolvedGithubRepo {
	owner: string;
	name: string;
	/** Canonical local clone path. */
	repoPath: string;
}

/**
 * Resolve `{owner, name, repoPath}` for a project from the **live** local
 * git remote. Cloud `repoCloneUrl` and cached `projects.repoOwner`/`repoName`
 * are setup-time snapshots that drift on rename/fork/remote re-point;
 * GitHub queries must target wherever the remote points right now.
 *
 * `rev-parse --show-toplevel` validates the path is a git repo.
 * `getGitHubRemotes` reads via `git config --get-regexp ^remote\..*\.url$`
 * to avoid `git remote -v`'s `[blob:none]` partial-clone markers.
 *
 * Remote preference: configured `remoteName` → `origin` → first GitHub remote.
 */
export async function resolveGithubRepo(
	ctx: HostServiceContext,
	projectId: string,
): Promise<ResolvedGithubRepo> {
	const local = getLocalProject(ctx.db, projectId);
	if (!local?.repoPath) {
		throw projectNotSetupError(projectId);
	}

	// Only a folder git reads as not in a repository is marked for the page's
	// calm state: missing git, a refused permission and the rest stay errors.
	let gitRoot: string | null;
	try {
		gitRoot = await tryRevParseGitRoot(local.repoPath);
	} catch (err) {
		throw new TRPCError({
			code: "BAD_REQUEST",
			message: `Failed to inspect git repository at ${local.repoPath}`,
			cause: err,
		});
	}
	if (gitRoot === null) {
		// A folder that is gone reads as null too, and is a real error (as in Rust).
		const stat = statSync(local.repoPath, { throwIfNoEntry: false });
		throw new TRPCError({
			code: "BAD_REQUEST",
			message: `Failed to inspect git repository at ${local.repoPath}`,
			cause: stat?.isDirectory()
				? ({
						kind: "NOT_A_GIT_REPOSITORY",
						projectId,
					} satisfies GithubRepoUnavailableCause)
				: undefined,
		});
	}

	const remotes = await getGitHubRemotes(createUserSimpleGit(gitRoot));
	const preferred =
		(local.remoteName ? remotes.get(local.remoteName) : undefined) ??
		remotes.get("origin") ??
		remotes.values().next().value;

	if (!preferred) {
		throw new TRPCError({
			code: "BAD_REQUEST",
			message: `Repository at ${gitRoot} has no GitHub remote.`,
			cause: {
				kind: "NO_GITHUB_REMOTE",
				projectId,
			} satisfies GithubRepoUnavailableCause,
		});
	}

	return {
		owner: preferred.owner,
		name: preferred.name,
		repoPath: gitRoot,
	};
}
