import { msg } from "@lingui/core/macro";
import { i18n } from "@organon/i18n";
import { BrowserWindow, Menu } from "electron";
import { buildLinkMenuItems } from "main/lib/browser/guest-context-menu";
import { isWebLink } from "shared/link-browser";
import { MAIL_BODY_FRAME_NAME } from "shared/mail/frame";

/**
 * The right-click menu for a message's body: its links and its text. The body
 * is a frame inside the app's own page, so the menu leaves out Back, Reload and
 * the page items, which would act on the app.
 */
export function buildMailContextMenu(
	wc: Electron.WebContents,
	params: Electron.ContextMenuParams,
	openInNewTab: (url: string) => void,
): Electron.MenuItemConstructorOptions[] {
	const { linkURL, selectionText, editFlags } = params;
	const menuItems = linkURL
		? buildLinkMenuItems(linkURL, {
				// A mail address opens in the mail app, never in a tab.
				openInNewTab: isWebLink(linkURL) ? openInNewTab : undefined,
			})
		: [];
	if (selectionText) {
		menuItems.push({
			label: i18n._(msg({ message: "Copy" })),
			enabled: editFlags.canCopy,
			click: () => wc.copy(),
		});
	}
	menuItems.push({
		label: i18n._(msg({ message: "Select All" })),
		enabled: editFlags.canSelectAll,
		click: () => wc.selectAll(),
	});
	return menuItems;
}

/**
 * Gives a message's body the right-click menu Messages pages have. Electron
 * shows none of its own, and the app's edit menu covers editable fields only.
 */
export function attachMailContextMenu(
	wc: Electron.WebContents,
	openInNewTab: (url: string) => void,
): void {
	wc.on("context-menu", (_event, params) => {
		if (params.isEditable || params.frame?.name !== MAIL_BODY_FRAME_NAME) {
			return;
		}
		const menu = Menu.buildFromTemplate(
			buildMailContextMenu(wc, params, openInNewTab),
		);
		const window = BrowserWindow.fromWebContents(wc);
		menu.popup(window ? { window } : undefined);
	});
}
