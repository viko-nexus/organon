/** One inbox for every account, newest first. */
export function mergeInboxes<T extends { date: string | null }>(
	lists: T[][],
	limit: number,
): T[] {
	return lists
		.flat()
		.sort((a, b) => Date.parse(b.date ?? "") - Date.parse(a.date ?? "") || 0)
		.slice(0, limit);
}
