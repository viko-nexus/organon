import { createContext, useContext } from "react";

export interface ProjectFoldersMenu {
	folders: Array<{ key: string; label: string }>;
	folderKeyOf: (projectId: string) => string | null;
	isMovedByHand: (projectId: string) => boolean;
	assignProject: (projectId: string, folderKey: string | null) => void;
}

/** Lets a project's context menu move it between sidebar folders (D-16). */
export const ProjectFoldersContext = createContext<ProjectFoldersMenu | null>(
	null,
);

export function useProjectFoldersMenu(): ProjectFoldersMenu | null {
	return useContext(ProjectFoldersContext);
}
