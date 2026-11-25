import { isOAuthAuthorizationUrl } from "main/lib/browser/popup-window";
import { isWebLink } from "shared/link-browser";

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

/**
 * What a page opened from Mail or Messages gets for `window.open`. A sign-in
 * popup ("Continue with Google") hands its result back through
 * `window.opener`, so it stays a real popup on the same session; loading it
 * in place of the page drops the opener and the sign-in never finishes. Only
 * sign-in gets a window: an OAuth authorization URL, or a blank window that
 * auth libraries fill in afterwards. These pages come from email and chats,
 * so any other new window, sized or not, loads in the same page.
 */
export function linkWindowOpen(
	details: Pick<Electron.HandlerDetails, "disposition" | "url">,
): LinkWindowOpen {
	if (isOAuthAuthorizationUrl(details.url) || isAboutUrl(details.url)) {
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
