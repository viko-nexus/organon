import {
	type ActivePaneStatus,
	getHighestPriorityStatus,
	type PaneStatus,
} from "shared/tabs-types";

/**
 * A workspace's attention status and unread state, from its terminals and the
 * user's manual unread mark.
 */
export function deriveWorkspaceStatus({
	terminalStatuses,
	hasManualUnread,
}: {
	terminalStatuses: Iterable<PaneStatus>;
	hasManualUnread: boolean;
}): { status: ActivePaneStatus | null; isUnread: boolean } {
	const statuses = [...terminalStatuses];
	return {
		status: getHighestPriorityStatus([
			hasManualUnread ? "review" : undefined,
			...statuses,
		]),
		isUnread:
			hasManualUnread ||
			statuses.some((status) => status === "review" || status === "failed"),
	};
}
