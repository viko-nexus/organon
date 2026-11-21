/** Up to two letters for an account without a photo. */
export function mailInitials(name: string, email: string): string {
	const words = name.trim().split(/\s+/).filter(Boolean);
	const source =
		words.length > 0
			? words
			: (email.split("@")[0] ?? "").split(/[._-]+/).filter(Boolean);
	const letters = source
		.slice(0, 2)
		.map((word) => word[0]?.toUpperCase() ?? "")
		.join("");
	return letters || "?";
}

/** A steady hue per address, so each account keeps its colour. */
export function avatarHue(email: string): number {
	let hash = 0;
	for (const char of email.toLowerCase()) {
		hash = (hash * 31 + char.charCodeAt(0)) >>> 0;
	}
	return hash % 360;
}
