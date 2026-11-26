import { EventEmitter } from "node:events";
import { app, session } from "electron";
import { appState } from "main/lib/app-state";
import { downloadManager } from "main/lib/browser/download-manager";
import { attachGuestContextMenu } from "main/lib/browser/guest-context-menu";
import { presentAsChrome } from "main/lib/browser/pane-session";
import { allowInPlaceNavigation } from "main/lib/browser/popup-window";
import { safeOpenExternal } from "main/lib/safe-url";
import {
	isWebLink,
	LINK_BROWSER_PARTITION,
	unwrapRedirectLink,
} from "shared/link-browser";
import { linkWindowOpen, SIGN_IN_POPUP } from "./link-window-open";

export type LinkSource = "mail" | "messages";

export interface LinkBrowserEvent {
	type: "open";
	url: string;
	source: LinkSource;
	/** How the page shows it: a header tab or a side panel. */
	mode: "tab" | "panel";
}

export const linkBrowserEvents = new EventEmitter();

/** A page in the link panel may go full screen and copy; nothing else. */
const ALLOWED_PERMISSIONS = new Set([
	"fullscreen",
	"clipboard-sanitized-write",
]);

let linkSession: Electron.Session | null = null;

/** Sign-in popups open from one tab, shared by the tab and every popup it led to. */
const popupBudgets = new WeakMap<Electron.WebContents, { open: number }>();

function popupBudgetOf(contents: Electron.WebContents): { open: number } {
	let budget = popupBudgets.get(contents);
	if (!budget) {
		budget = { open: 0 };
		popupBudgets.set(contents, budget);
	}
	return budget;
}

/** Readies the link panel's session and keeps its new windows in the panel. */
export function initLinkBrowser(): void {
	linkSession = session.fromPartition(LINK_BROWSER_PARTITION);
	presentAsChrome(linkSession);
	linkSession.setPermissionRequestHandler((_contents, permission, callback) =>
		callback(ALLOWED_PERMISSIONS.has(permission)),
	);
	linkSession.setPermissionCheckHandler((_contents, permission) =>
		ALLOWED_PERMISSIONS.has(permission),
	);
	downloadManager.watchSession(linkSession);
	app.on("web-contents-created", (_event, contents) => {
		if (contents.session !== linkSession) return;
		attachGuestContextMenu(contents);
		contents.setWindowOpenHandler((details) => {
			const decision = linkWindowOpen(
				details,
				contents.getURL(),
				popupBudgetOf(contents).open,
			);
			if (decision.kind === "popup") return SIGN_IN_POPUP;
			if (decision.kind === "load") void contents.loadURL(decision.url);
			return { action: "deny" };
		});
		// Fires only for a window the handler allowed, a sign-in popup. It
		// shares its opener's budget, so popups opening popups stay under the
		// cap. It navigates in place: the app-wide guard would send it to the
		// default browser, away from this session's cookies.
		contents.on("did-create-window", (window) => {
			const budget = popupBudgetOf(contents);
			budget.open += 1;
			popupBudgets.set(window.webContents, budget);
			allowInPlaceNavigation(window.webContents);
			window.once("closed", () => {
				budget.open -= 1;
			});
		});
	});
}

/**
 * Opens a link from Mail or Messages: in Organon's link panel when the owner
 * chose it and a window is there to show it, else in the default browser.
 * `mode` is the place the owner picked for this one link, such as "Open Link
 * in New Tab" from the right-click menu; it wins over the setting.
 */
export function openLinkFrom(
	source: LinkSource,
	link: string,
	mode?: LinkBrowserEvent["mode"],
): void {
	if (!isWebLink(link)) return;
	const url = unwrapRedirectLink(link);
	const target = mode ?? appState.data.linksState.mailAndMessages;
	if (target !== "external" && linkBrowserEvents.listenerCount("event") > 0) {
		linkBrowserEvents.emit("event", {
			type: "open",
			url,
			source,
			mode: target,
		} satisfies LinkBrowserEvent);
		return;
	}
	void safeOpenExternal(url);
}
