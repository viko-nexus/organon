interface WorkspaceLike {
	id: string;
	projectId: string | null;
	hostId: string;
	type: "local" | "worktree" | "session";
	createdAt: Date | string | number;
}

function time(value: WorkspaceLike["createdAt"]): number {
	const ms = new Date(value).getTime();
	return Number.isNaN(ms) ? Number.POSITIVE_INFINITY : ms;
}

/**
 * The workspace that shows a project's folder as it is: the oldest local
 * workspace of that project on the given host, or null when there is none.
 */
export function pickProjectFolderWorkspace<T extends WorkspaceLike>(
	workspaces: readonly T[],
	projectId: string,
	hostId: string,
): T | null {
	let best: T | null = null;
	for (const workspace of workspaces) {
		if (
			workspace.type !== "local" ||
			workspace.projectId !== projectId ||
			workspace.hostId !== hostId
		) {
			continue;
		}
		if (best === null || time(workspace.createdAt) < time(best.createdAt)) {
			best = workspace;
		}
	}
	return best;
}
