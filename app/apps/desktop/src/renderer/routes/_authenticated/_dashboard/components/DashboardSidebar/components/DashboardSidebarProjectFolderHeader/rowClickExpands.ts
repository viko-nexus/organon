/**
 * Whether a click on a folder's row opens it: only when it selects a
 * collapsed folder. A row click never collapses; the chevron does that.
 */
export function rowClickExpands(folder: {
	isSelected: boolean;
	isCollapsed: boolean;
}): boolean {
	return !folder.isSelected && folder.isCollapsed;
}
