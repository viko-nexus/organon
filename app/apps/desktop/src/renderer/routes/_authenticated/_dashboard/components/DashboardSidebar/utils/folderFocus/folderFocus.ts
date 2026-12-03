/** Folder key -> the project opened in it; that folder shows only this project. */
export type FolderFocus = Record<string, string>;

/** Opening a project focuses its folder on it; closing it shows the rest again. */
export function toggleFolderFocus(
	focus: FolderFocus,
	folderKey: string,
	projectId: string,
	opens: boolean,
): FolderFocus {
	const { [folderKey]: _previous, ...rest } = focus;
	return opens ? { ...rest, [folderKey]: projectId } : rest;
}

/** Closing a folder clears its focus and that of the folders inside it. */
export function clearFolderFocus(
	focus: FolderFocus,
	folderKey: string,
): FolderFocus {
	return Object.fromEntries(
		Object.entries(focus).filter(
			([key]) => key !== folderKey && !key.startsWith(`${folderKey}/`),
		),
	);
}

/** Open chats take priority over expanded rows; ambiguous folders keep every project visible. */
export function focusFromOpenProjects(
	folders: ReadonlyArray<{
		key: string;
		openProjectIds: readonly string[];
		chatProjectIds?: readonly string[];
	}>,
): FolderFocus {
	return Object.fromEntries(
		folders.flatMap(({ key, openProjectIds, chatProjectIds }) => {
			const candidates = chatProjectIds?.length
				? chatProjectIds
				: openProjectIds;
			return candidates.length === 1 ? [[key, candidates[0]]] : [];
		}),
	);
}
