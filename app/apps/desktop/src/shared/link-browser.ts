/** Links opened from Mail and Messages keep their own cookies and sign-ins. */
export const LINK_BROWSER_PARTITION = "persist:organon-links";

/** A tab in the page's header, a panel beside the page, or the OS browser. */
export type LinkOpenTarget = "tab" | "panel" | "external";

export interface LinksSettings {
	/** Where a link clicked in Mail or Messages opens. */
	mailAndMessages: LinkOpenTarget;
}

export const DEFAULT_LINKS_SETTINGS: LinksSettings = Object.freeze({
	mailAndMessages: "tab",
});

export function normalizeLinksSettings(raw: unknown): LinksSettings {
	const value = (raw ?? {}) as Partial<Record<keyof LinksSettings, unknown>>;
	const target = value.mailAndMessages;
	return {
		mailAndMessages:
			target === "panel" || target === "external" ? target : "tab",
	};
}

/** Only web pages open in Organon's panel; mailto and the rest stay with the OS. */
export function isWebLink(url: string): boolean {
	try {
		const { protocol } = new URL(url);
		return protocol === "http:" || protocol === "https:";
	} catch {
		return false;
	}
}

const GOOGLE_HOST =
	/^(?:www\.)?google\.(?:com|[a-z]{2}|co\.[a-z]{2}|com\.[a-z]{2})$/;

/**
 * The page a Google redirect link (`google.com/url?q=…`, as Google Chat and
 * Gmail write links) points to. Opened as is, outside a signed-in Google
 * session, it stops on Google's "Redirect Notice" page.
 */
export function unwrapRedirectLink(url: string): string {
	let current = url;
	for (let hop = 0; hop < MAX_REDIRECT_HOPS; hop++) {
		const target = redirectTargetOf(current);
		if (!target) break;
		current = target;
	}
	return current;
}

const MAX_REDIRECT_HOPS = 3;

function redirectTargetOf(url: string): string | null {
	try {
		const parsed = new URL(url);
		if (!GOOGLE_HOST.test(parsed.hostname) || parsed.pathname !== "/url") {
			return null;
		}
		const target =
			parsed.searchParams.get("q") ?? parsed.searchParams.get("url");
		return target && isWebLink(target) ? target : null;
	} catch {
		return null;
	}
}
