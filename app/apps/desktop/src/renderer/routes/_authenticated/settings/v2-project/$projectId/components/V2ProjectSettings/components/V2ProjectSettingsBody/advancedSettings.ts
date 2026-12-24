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

/** The host-wide branch prefix; the host reports `none` when never set. */
export interface HostBranchPrefix {
	mode: string;
	customPrefix: string | null;
}

/**
 * A project's branch prefix counts as custom only when it resolves to
 * something other than the host-wide default: `null` uses that default, and
 * a project `none` under a host `none` changes nothing.
 */
function branchPrefixIsCustom(
	project: AdvancedValues,
	host: HostBranchPrefix,
): boolean {
	const mode = project.branchPrefixMode;
	if (!mode) return false;
	if (mode !== host.mode) return true;
	return (
		mode === "custom" &&
		(project.branchPrefixCustom ?? "").trim() !==
			(host.customPrefix ?? "").trim()
	);
}

/** True when a field of the Advanced section holds anything but its default. */
export function hasCustomAdvancedSettings(
	project: AdvancedValues | null | undefined,
	// shortcut: until the host answers, its default is taken as never set.
	host: HostBranchPrefix = { mode: "none", customPrefix: null },
): boolean {
	if (!project) return false;
	return Boolean(
		branchPrefixIsCustom(project, host) ||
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
	hostBranchPrefix?: HostBranchPrefix;
	searchQuery: string;
	focusField: string | null;
}): boolean {
	if (hasCustomAdvancedSettings(input.project, input.hostBranchPrefix))
		return true;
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
