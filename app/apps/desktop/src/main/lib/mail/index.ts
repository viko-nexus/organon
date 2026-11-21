import { EventEmitter } from "node:events";
import path from "node:path";
import { msg } from "@lingui/core/macro";
import { i18n } from "@organon/i18n";
import { app, safeStorage } from "electron";
import { appState } from "main/lib/app-state";
import { dockBadge } from "main/lib/dock-badge";
import { showMessagesNotification } from "main/lib/messages";
import { getFocusedOrLastWindow } from "main/lib/window-registry/window-registry";
import { normalizeMailSettings } from "shared/mail/settings";
import type { MailEvent } from "shared/mail/types";
import { createMailSecrets } from "./mail-secrets";
import { createMailService } from "./mail-service";

export {
	deleteMailAvatar,
	readMailAvatars,
	saveMailAvatar,
} from "./mail-avatars";
export { detectMailProvider } from "./mail-detect";
export { MailError, toMailError } from "./mail-service";

export const mailSettings = () =>
	normalizeMailSettings(appState.data.mailState);

export const mailSecrets = createMailSecrets({
	file: () => path.join(app.getPath("userData"), "mail-secrets.json"),
	encrypt: (plain) => safeStorage.encryptString(plain),
	decrypt: (data) => safeStorage.decryptString(data),
});

export const mailEvents = new EventEmitter();
export const emitMailEvent = (event: MailEvent) =>
	mailEvents.emit("event", event);

export const mailService = createMailService({
	getAccounts: () => mailSettings().accounts,
	getPassword: (accountId) => mailSecrets.get(accountId),
	downloadsDir: () => app.getPath("downloads"),
	onNewMail: (account, message, more) => {
		const settings = mailSettings();
		if (!settings.notifications) return;
		const sender = message.from?.name || message.from?.address || account.email;
		const subject = message.subject;
		const body = settings.showPreview
			? more > 0
				? i18n._(msg({ message: `${subject} (and ${more} more)` }))
				: subject
			: i18n._(msg({ message: "New email" }));
		showMessagesNotification(
			{
				title: settings.showPreview ? sender : account.email,
				subtitle: settings.showPreview ? account.email : undefined,
				body,
				silent: !settings.sound,
			},
			() => {
				const window = getFocusedOrLastWindow();
				if (window?.isMinimized()) window.restore();
				window?.show();
				window?.focus();
				emitMailEvent({
					type: "open",
					accountId: account.id,
					folder: message.folder,
					uid: message.uid,
				});
			},
		);
	},
});

mailService.onEvent((event) => {
	emitMailEvent(event);
	if (event.type === "unread") dockBadge.setSource("mail", event.total, false);
});

export function initMail(): void {
	mailService.sync();
	app.on("before-quit", () => mailService.stopAll());
}
