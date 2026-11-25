import path from "node:path";
import { app, session } from "electron";
import { downloadManager } from "main/lib/browser/download-manager";
import { presentAsChrome } from "main/lib/browser/pane-session";
import { allowInPlaceNavigation } from "main/lib/browser/popup-window";
import { openLinkFrom } from "main/lib/link-browser";
import {
	isMessagesSignInPopup,
	SIGN_IN_POPUP,
} from "main/lib/link-browser/link-window-open";
import { isMessagesPartition } from "shared/messages/catalog";
import { deleteMessagesAvatar } from "./messages-avatar";
import { isMessagesPermissionAllowed } from "./messages-permissions";
import {
	cleanMessagesCache,
	type MessagesStorage,
	measureMessagesStorage,
} from "./messages-storage";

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

/** Links a Messages page opens in a new window go to the link panel or the default browser. */
export function initMessagesSessions(): void {
	app.on("web-contents-created", (_event, contents) => {
		if (!preparedSessions.has(contents.session)) return;
		contents.setWindowOpenHandler((details) => {
			// A sign-in popup stays on the account's own session; links go out.
			if (isMessagesSignInPopup(details)) return SIGN_IN_POPUP;
			openLinkFrom("messages", details.url);
			return { action: "deny" };
		});
		contents.on("did-create-window", (window) => {
			allowInPlaceNavigation(window.webContents);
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
