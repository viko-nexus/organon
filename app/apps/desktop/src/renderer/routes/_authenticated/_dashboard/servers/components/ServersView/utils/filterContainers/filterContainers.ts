import type { ServerContainer } from "shared/servers";

/** Containers whose name or image holds the search text, in any case. */
export function filterContainers(
	items: ServerContainer[],
	query: string,
): ServerContainer[] {
	const needle = query.trim().toLowerCase();
	if (!needle) return items;
	return items.filter(
		(item) =>
			item.name.toLowerCase().includes(needle) ||
			item.image.toLowerCase().includes(needle),
	);
}
