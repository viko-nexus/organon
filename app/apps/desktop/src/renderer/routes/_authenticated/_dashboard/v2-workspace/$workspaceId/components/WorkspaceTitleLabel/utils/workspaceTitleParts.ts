export interface WorkspaceTitleParts {
	project: string | null;
	workspace: string;
	branch: string | null;
}

/** What the title bar says about the open workspace. */
export function workspaceTitleParts({
	projectName,
	workspaceName,
	branch,
}: {
	projectName: string | null | undefined;
	workspaceName: string;
	branch: string | null | undefined;
}): WorkspaceTitleParts {
	const trimmedBranch = branch?.trim() || null;
	return {
		project: projectName?.trim() || null,
		workspace: workspaceName,
		branch:
			trimmedBranch && trimmedBranch !== workspaceName.trim()
				? trimmedBranch
				: null,
	};
}
