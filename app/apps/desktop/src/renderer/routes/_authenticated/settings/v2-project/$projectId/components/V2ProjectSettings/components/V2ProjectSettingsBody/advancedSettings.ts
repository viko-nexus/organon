import {
	getMatchingItemsForSection,
	SETTING_ITEM_ID,
} from "renderer/routes/_authenticated/settings/utils/settings-search";

/** Deep-link targets (`?focus=`) that sit in the Advanced section. */
const ADVANCED_FOCUS_FIELDS = new Set([
	"naming-instructions",
	"sparse-checkout",
]);

const ADVANCED_SEARCH_ITEMS = new Set<string>([
	SETTING_ITEM_ID.PROJECT_BRANCH_PREFIX,
	SETTING_ITEM_ID.PROJECT_NAMING_INSTRUCTIONS,
	SETTING_ITEM_ID.PROJECT_WORKTREE_LOCATION,
	SETTING_ITEM_ID.PROJECT_SPARSE_CHECKOUT,
]);

interface AdvancedValues {
	branchPrefixMode?: string | null;
	branchPrefixCustom?: string | null;
	namingInstructions?: string | null;
	worktreeBaseDir?: string | null;
	sparseCheckoutPaths?: readonly string[] | null;
}

/** True when a field of the Advanced section holds anything but its default. */
export function hasCustomAdvancedSettings(
	project: AdvancedValues | null | undefined,
): boolean {
	if (!project) return false;
	return Boolean(
		project.branchPrefixMode ||
			project.branchPrefixCustom?.trim() ||
			project.namingInstructions?.trim() ||
			project.worktreeBaseDir ||
			(project.sparseCheckoutPaths?.length ?? 0) > 0,
	);
}

/**
 * The Advanced section starts open when it holds a custom value, a settings
 * search matches one of its fields, or a deep link points into it; else closed.
 */
export function advancedOpensByDefault(input: {
	project: AdvancedValues | null | undefined;
	searchQuery: string;
	focusField: string | null;
}): boolean {
	if (hasCustomAdvancedSettings(input.project)) return true;
	if (input.focusField && ADVANCED_FOCUS_FIELDS.has(input.focusField))
		return true;
	const query = input.searchQuery.trim();
	return (
		query !== "" &&
		getMatchingItemsForSection(query, "project").some((item) =>
			ADVANCED_SEARCH_ITEMS.has(item.id),
		)
	);
}
