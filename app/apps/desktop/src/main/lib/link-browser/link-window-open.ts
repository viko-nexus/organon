import {
	isOAuthAuthorizationUrl,
	isPopupDisposition,
} from "main/lib/browser/popup-window";
import { isWebLink } from "shared/link-browser";
import { getDomain } from "tldts";

export type LinkWindowOpen =
	| { kind: "popup" }
	| { kind: "load"; url: string }
	| { kind: "deny" };

function isAboutUrl(url: string): boolean {
	try {
		return new URL(url).protocol === "about:";
	} catch {
		return false;
	}
}

/** The registrable domain ("notion.com" for app.notion.com), or the host when there is none. */
function siteOf(url: string): string | null {
	if (!isWebLink(url)) return null;
	const { hostname } = new URL(url);
	return getDomain(hostname) ?? hostname;
}

/** A sized `window.open` to the opening page's own site, as Notion's Google button does. */
function isSameSitePopup(
	details: Pick<Electron.HandlerDetails, "disposition" | "url">,
	openerUrl: string,
): boolean {
	if (!isPopupDisposition(details.disposition)) return false;
	const site = siteOf(details.url);
	return site !== null && site === siteOf(openerUrl);
}

/**
 * What a page opened from Mail or Messages gets for `window.open`. A sign-in
 * popup ("Continue with Google") hands its result back through
 * `window.opener`, so it stays a real popup on the same session; loading it
 * in place of the page drops the opener and the sign-in never finishes. Only
 * sign-in gets a window: an OAuth authorization URL, a blank window that auth
 * libraries fill in afterwards, or a sized popup to the page's own site, which
 * is how Notion starts its Google sign-in. These pages come from email and
 * chats, so any other new window loads in the same page.
 */
export function linkWindowOpen(
	details: Pick<Electron.HandlerDetails, "disposition" | "url">,
	openerUrl: string,
): LinkWindowOpen {
	if (
		isOAuthAuthorizationUrl(details.url) ||
		isAboutUrl(details.url) ||
		isSameSitePopup(details, openerUrl)
	) {
		return { kind: "popup" };
	}
	return isWebLink(details.url)
		? { kind: "load", url: details.url }
		: { kind: "deny" };
}

/** Sign-in popups a page may have open at once; past this, they load in the page. */
export const MAX_SIGN_IN_POPUPS = 2;

/** A sign-in popup: no fullscreen, and it closes with the page that opened it. */
export const SIGN_IN_POPUP: Electron.WindowOpenHandlerResponse = {
	action: "allow",
	outlivesOpener: false,
	overrideBrowserWindowOptions: {
		autoHideMenuBar: true,
		fullscreenable: false,
	},
};
