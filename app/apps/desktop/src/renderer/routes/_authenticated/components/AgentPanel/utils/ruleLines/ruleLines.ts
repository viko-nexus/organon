/** One rule per line; blank lines are ignored. */
export function ruleLines(text: string): string[] {
	return text
		.split("\n")
		.map((line) => line.trim())
		.filter(Boolean);
}

/**
 * The first line that is not `Tool` or `Tool(what)`. Claude takes such a line for the name of a
 * tool nobody has, so the rule would never hold and nobody would know.
 */
export function firstBadRule(lines: readonly string[]): string | null {
	return (
		lines.find((line) => !/^([A-Z]|mcp__)[\w*-]*(\(.+\))?$/.test(line)) ?? null
	);
}
