function candidates(alias: string): [string, string] {
	const segments = alias.split(/[-_.]/).filter(Boolean);
	const first = segments[0] ?? alias;
	const head = first.charAt(0).toUpperCase();
	if (segments.length > 1) {
		const last = segments.at(-1) ?? "";
		return [
			head + last.charAt(0).toUpperCase(),
			head + last.slice(0, 2).toUpperCase(),
		];
	}
	const digits = /(\d+)$/.exec(first)?.[1];
	return [
		digits ? head + digits : first.slice(0, 2).toUpperCase(),
		first.slice(0, 3).toUpperCase(),
	];
}

/**
 * A short label per server for the strip, unique on screen: initials, then a
 * longer form for servers that share them (doasas, doasas4 → DO, D4;
 * chronicle-hermes-pm, -pnc → CPM, CPN), then a number as the last resort.
 */
export function stripLabels(aliases: string[]): Record<string, string> {
	const short = new Map(aliases.map((alias) => [alias, candidates(alias)]));
	const groups = new Map<string, string[]>();
	for (const alias of aliases) {
		const key = short.get(alias)?.[0] ?? alias;
		groups.set(key, [...(groups.get(key) ?? []), alias]);
	}
	const labels: Record<string, string> = {};
	const taken = new Set(
		[...groups.keys()].filter((key) => groups.get(key)?.length === 1),
	);
	for (const [key, members] of groups) {
		if (members.length === 1) {
			labels[members[0] as string] = key;
			continue;
		}
		const longer = members.map((alias) => short.get(alias)?.[1] ?? alias);
		const distinct =
			new Set(longer).size === longer.length &&
			longer.every((label) => !taken.has(label));
		members.forEach((alias, index) => {
			const label = distinct
				? (longer[index] as string)
				: index === 0
					? key
					: `${key}${index + 1}`;
			labels[alias] = label;
			taken.add(label);
		});
	}
	return labels;
}
