import { msg } from "@lingui/core/macro";
import { i18n } from "@organon/i18n";

/** The periods the host accepts (`settings.chatRetention.set`); 0 keeps chats forever. */
export const CHAT_RETENTION_CHOICES = [30, 90, 180, 365, 0] as const;
export type ChatRetentionDays = (typeof CHAT_RETENTION_CHOICES)[number];

export function chatRetentionLabel(days: number): string {
	switch (days) {
		case 30:
			return i18n._(msg({ message: "1 month" }));
		case 90:
			return i18n._(msg({ message: "3 months" }));
		case 180:
			return i18n._(msg({ message: "6 months" }));
		case 365:
			return i18n._(msg({ message: "1 year" }));
		default:
			return i18n._(msg({ message: "Forever" }));
	}
}
