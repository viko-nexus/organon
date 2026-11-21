/** Initials and a colour for a folder's button in the icon rail. */
export function folderBadge(
	label: string,
	key: string,
): { initials: string; hue: number } {
	const words = label
		.replace(/([a-z])([A-Z])/g, "$1 $2")
		.split(/[\s\-_.]+/)
		.filter(Boolean);
	const initials = words
		.slice(0, 2)
		.map((word) => word[0]?.toUpperCase() ?? "")
		.join("");
	let hash = 0;
	for (const char of key) hash = (hash * 31 + char.charCodeAt(0)) >>> 0;
	return { initials: initials || "?", hue: hash % 360 };
}
