export type GithubRepoUnavailableKind =
	| "NOT_A_GIT_REPOSITORY"
	| "NO_GITHUB_REMOTE";

export interface GithubRepoUnavailable {
	kind: GithubRepoUnavailableKind;
	projectId: string;
}

/**
 * The host marks a project it cannot search on GitHub (a plain folder, or a
 * repository without a GitHub remote) in `data.githubRepoUnavailable`. That is
 * a state of the project, not a failure, so the page shows it calmly.
 */
export function readGithubRepoUnavailable(
	error: unknown,
): GithubRepoUnavailable | null {
	const data = (error as { data?: unknown } | null | undefined)?.data;
	if (!data || typeof data !== "object") return null;
	const cause = (data as { githubRepoUnavailable?: unknown })
		.githubRepoUnavailable;
	if (!cause || typeof cause !== "object") return null;
	const { kind, projectId } = cause as { kind?: unknown; projectId?: unknown };
	if (kind !== "NOT_A_GIT_REPOSITORY" && kind !== "NO_GITHUB_REMOTE") {
		return null;
	}
	return typeof projectId === "string" ? { kind, projectId } : null;
}

/**
 * Splits a list's errors: the first project without a GitHub repository, and
 * the first real error, which is never hidden behind it whatever the order.
 */
export function splitListErrors(errors: readonly Error[]): {
	repoUnavailable: GithubRepoUnavailable | null;
	error: Error | null;
} {
	let repoUnavailable: GithubRepoUnavailable | null = null;
	let error: Error | null = null;
	for (const candidate of errors) {
		const unavailable = readGithubRepoUnavailable(candidate);
		if (unavailable) repoUnavailable ??= unavailable;
		else error ??= candidate;
	}
	return { repoUnavailable, error };
}
