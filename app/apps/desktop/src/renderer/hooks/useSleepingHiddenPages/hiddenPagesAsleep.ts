/** A hidden web page is unloaded after this long, unless pages are kept loaded. */
export const HIDDEN_PAGE_SLEEP_MS = 10 * 60_000;

/**
 * The pages hidden for at least HIDDEN_PAGE_SLEEP_MS. `hiddenSince` is kept by
 * the caller across calls: a page starts its clock when first seen hidden, and
 * loses it when shown or closed.
 */
export function hiddenPagesAsleep(
	hiddenSince: Map<string, number>,
	ids: readonly string[],
	shownId: string | null,
	now: number,
): Set<string> {
	for (const id of hiddenSince.keys()) {
		if (!ids.includes(id) || id === shownId) hiddenSince.delete(id);
	}
	const asleep = new Set<string>();
	for (const id of ids) {
		if (id === shownId) continue;
		const since = hiddenSince.get(id) ?? now;
		hiddenSince.set(id, since);
		if (now - since >= HIDDEN_PAGE_SLEEP_MS) asleep.add(id);
	}
	return asleep;
}
