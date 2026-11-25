import {
	isOAuthAuthorizationUrl,
	isPopupDisposition,
	shouldOpenAsPopup,
} from "main/lib/browser/popup-window";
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
 * `window.opener`, so it stays a real popup on the same session, as in the
 * browser pane; loading it in place of the page drops the opener and the
 * sign-in never finishes. Any other new window loads in the same page.
 */
export function linkWindowOpen(
	details: Pick<Electron.HandlerDetails, "disposition" | "url">,
): LinkWindowOpen {
	if (!isWebLink(details.url) && !isAboutUrl(details.url)) {
		return { kind: "deny" };
	}
	if (shouldOpenAsPopup(details)) return { kind: "popup" };
	return isWebLink(details.url)
		? { kind: "load", url: details.url }
		: { kind: "deny" };
}

/**
 * For a Messages page (WhatsApp, Telegram, Google Chat): a sign-in or a sized
 * popup stays a popup on the account's session. Its links, and blank windows
 * that a page fills in later, keep going to the link tab or the browser.
 */
export function isMessagesSignInPopup(
	details: Pick<Electron.HandlerDetails, "disposition" | "url">,
): boolean {
	return (
		isWebLink(details.url) &&
		(isPopupDisposition(details.disposition) ||
			isOAuthAuthorizationUrl(details.url))
	);
}

/** A sign-in popup: no fullscreen, and it closes with the page that opened it. */
export const SIGN_IN_POPUP: Electron.WindowOpenHandlerResponse = {
	action: "allow",
	outlivesOpener: false,
	overrideBrowserWindowOptions: {
		autoHideMenuBar: true,
		fullscreenable: false,
	},
};
