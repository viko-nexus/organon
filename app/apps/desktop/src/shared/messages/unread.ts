import type { MessagesInstanceKey } from "./catalog";
import {
	type MessagesBadgeScope,
	type MessagesSettings,
	serviceKey,
} from "./settings";

export interface MessagesBadge {
	/** Chats with one person. */
	direct: number;
	/** Groups, channels and spaces. */
	indirect: number;
}

export function serviceUnread(
	badge: MessagesBadge | undefined,
	scope: MessagesBadgeScope,
): number {
	if (!badge) return 0;
	return badge.direct + (scope === "all" ? badge.indirect : 0);
}

export function totalUnread(
	settings: MessagesSettings,
	badges: Record<MessagesInstanceKey, MessagesBadge | undefined>,
): number {
	let total = 0;
	for (const service of settings.services) {
		if (!service.enabled) continue;
		total += serviceUnread(badges[serviceKey(service)], settings.badgeScope);
	}
	return total;
}
