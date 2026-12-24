const OLD_PREFIX = "/settings/usage";

/**
 * Where an old Settings → Usage link now goes: Usage moved under the
 * dashboard so it can open as a layer (phase 22). Path, search and hash stay.
 */
export function dashboardUsageHref(href: string): string {
	return href.startsWith(OLD_PREFIX)
		? `/usage${href.slice(OLD_PREFIX.length)}`
		: href;
}
