/** Links opened from Mail and Messages keep their own cookies and sign-ins. */
export const LINK_BROWSER_PARTITION = "persist:organon-links";

export type LinkOpenTarget = "organon" | "external";

export interface LinksSettings {
	/** Where a link clicked in Mail or Messages opens. */
	mailAndMessages: LinkOpenTarget;
}

export const DEFAULT_LINKS_SETTINGS: LinksSettings = Object.freeze({
	mailAndMessages: "organon",
});

export function normalizeLinksSettings(raw: unknown): LinksSettings {
	const value = (raw ?? {}) as Partial<Record<keyof LinksSettings, unknown>>;
	return {
		mailAndMessages:
			value.mailAndMessages === "external" ? "external" : "organon",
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
