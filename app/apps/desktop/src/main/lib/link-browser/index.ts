import { EventEmitter } from "node:events";
import { app, session } from "electron";
import { appState } from "main/lib/app-state";
import { downloadManager } from "main/lib/browser/download-manager";
import { presentAsChrome } from "main/lib/browser/pane-session";
import { safeOpenExternal } from "main/lib/safe-url";
import { isWebLink, LINK_BROWSER_PARTITION } from "shared/link-browser";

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

/** Readies the link panel's session and keeps its popups in the panel. */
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
		contents.setWindowOpenHandler(({ url }) => {
			if (isWebLink(url)) void contents.loadURL(url);
			return { action: "deny" };
		});
	});
}

/**
 * Opens a link from Mail or Messages: in Organon's link panel when the owner
 * chose it and a window is there to show it, else in the default browser.
 */
export function openLinkFrom(source: LinkSource, url: string): void {
	if (!isWebLink(url)) return;
	const target = appState.data.linksState.mailAndMessages;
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
