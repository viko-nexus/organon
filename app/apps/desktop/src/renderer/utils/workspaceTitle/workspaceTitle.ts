interface WorkspaceTitleInputs {
	type: "local" | "worktree" | "session";
	name: string;
	projectName: string | null;
}

/**
 * A project's main folder is created with the name "local", which says
 * nothing in a list of every project, so it reads as its project's name.
 */
export function workspaceTitle(workspace: WorkspaceTitleInputs): string {
	return workspace.type === "local" &&
		workspace.projectName &&
		workspace.name.trim().toLowerCase() === "local"
		? workspace.projectName
		: workspace.name;
}
