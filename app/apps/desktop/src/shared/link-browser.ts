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
