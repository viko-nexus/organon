/** Accounts whose unread count differs between two unread snapshots. */
export function accountsWithChangedUnread(
	previous: Record<string, number> | undefined,
	next: Record<string, number>,
): string[] {
	const before = previous ?? {};
	const ids = new Set([...Object.keys(before), ...Object.keys(next)]);
	return [...ids].filter((id) => (before[id] ?? 0) !== (next[id] ?? 0));
}
