import {
	type ActivePaneStatus,
	getHighestPriorityStatus,
} from "shared/tabs-types";

export function highestGroupStatus(
	entries: ReadonlyMap<string, { status: ActivePaneStatus | null }>,
	workspaceIds: readonly string[],
): ActivePaneStatus | null {
	return getHighestPriorityStatus(
		workspaceIds.map((id) => entries.get(id)?.status ?? undefined),
	);
}
