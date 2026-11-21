/**
 * The server list comes from the owner's `~/.ssh/config`: each named `Host`
 * alias, in order. Patterns (`*`, `?`, `!`) are defaults, not servers, and
 * `Match` blocks are left to `ssh` itself.
 */
export function parseSshConfigHosts(text: string): string[] {
	const hosts: string[] = [];
	for (const line of text.split(/\r?\n/)) {
		const match = /^\s*host\s+(.+?)\s*$/i.exec(line);
		if (!match?.[1]) continue;
		for (const name of match[1].split(/\s+/)) {
			if (/[*?!]/.test(name) || hosts.includes(name)) continue;
			hosts.push(name);
		}
	}
	return hosts;
}

/** The files an `Include` line names, as written (globs and `~` unexpanded). */
export function parseSshConfigIncludes(text: string): string[] {
	const includes: string[] = [];
	for (const line of text.split(/\r?\n/)) {
		const match = /^\s*include\s+(.+?)\s*$/i.exec(line);
		if (match?.[1]) includes.push(...match[1].split(/\s+/));
	}
	return includes;
}
