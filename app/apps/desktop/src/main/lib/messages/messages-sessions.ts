import path from "node:path";
import { app, session } from "electron";
import { downloadManager } from "main/lib/browser/download-manager";
import { attachGuestContextMenu } from "main/lib/browser/guest-context-menu";
import { presentAsChrome } from "main/lib/browser/pane-session";
import { openLinkFrom } from "main/lib/link-browser";
import { isMessagesPartition } from "shared/messages/catalog";
import { deleteMessagesAvatar } from "./messages-avatar";
import { isMessagesPermissionAllowed } from "./messages-permissions";
import {
	cleanMessagesCache,
	type MessagesStorage,
	measureMessagesStorage,
} from "./messages-storage";
import { followHostZoom } from "./messages-zoom";

const preparedSessions = new Set<Electron.Session>();

/** Readies the session of one Messages account before its webview loads. */
export function prepareMessagesSession(partition: string): void {
	assertMessagesPartition(partition);
	const messagesSession = session.fromPartition(partition);
	if (preparedSessions.has(messagesSession)) return;
	preparedSessions.add(messagesSession);
	presentAsChrome(messagesSession);
	messagesSession.setPermissionRequestHandler(
		(_contents, permission, callback) =>
			callback(isMessagesPermissionAllowed(permission)),
	);
	messagesSession.setPermissionCheckHandler((_contents, permission) =>
		isMessagesPermissionAllowed(permission),
	);
	messagesSession.registerPreloadScript({
		id: "messages-guest",
		type: "frame",
		filePath: path.join(__dirname, "../preload/messages-guest.js"),
	});
	downloadManager.watchSession(messagesSession);
}

/**
 * Links a Messages page opens in a new window go to the link panel or the
 * default browser. A right-click gets the page menu: a link opens in a new
 * tab or the default browser, or its address is copied.
 */
export function initMessagesSessions(): void {
	app.on("web-contents-created", (_event, contents) => {
		if (!preparedSessions.has(contents.session)) return;
		followHostZoom(contents);
		attachGuestContextMenu(contents, {
			openInNewTab: (url) => openLinkFrom("messages", url, "tab"),
		});
		contents.setWindowOpenHandler(({ url }) => {
			openLinkFrom("messages", url);
			return { action: "deny" };
		});
	});
}

function assertMessagesPartition(partition: string): void {
	if (!isMessagesPartition(partition)) {
		throw new Error(`Not a Messages partition: ${partition}`);
	}
}

const PERSIST_PREFIX = "persist:";

function partitionDir(partition: string): string {
	return path.join(
		app.getPath("userData"),
		"Partitions",
		partition.slice(PERSIST_PREFIX.length),
	);
}

export async function messagesStorage(
	partition: string,
): Promise<MessagesStorage> {
	assertMessagesPartition(partition);
	return measureMessagesStorage(partitionDir(partition));
}

export async function cleanMessagesSessionCache(
	partition: string,
): Promise<void> {
	assertMessagesPartition(partition);
	await cleanMessagesCache(session.fromPartition(partition));
}

export async function clearMessagesSession(partition: string): Promise<void> {
	assertMessagesPartition(partition);
	const messagesSession = session.fromPartition(partition);
	await messagesSession.clearStorageData();
	await messagesSession.clearCache();
	await messagesSession.clearCodeCaches({});
	await messagesSession.clearAuthCache();
	await deleteMessagesAvatar(
		partition.slice(`${PERSIST_PREFIX}messages-`.length),
	);
}
