import { MESSAGES_SERVICES, type MessagesInstanceKey } from "./catalog";
import {
	type MessagesBadgeScope,
	type MessagesServiceSettings,
	type MessagesSettings,
	serviceKey,
} from "./settings";

export interface MessagesBadge {
	/** Chats with one person. */
	direct: number;
	/** Groups, channels and spaces; muted chats for WhatsApp. */
	indirect: number;
}

/** A number for what counts; a dot when only other messages are new. */
export interface MessagesBadgeState {
	count: number;
	dot: boolean;
}

export function serviceBadge(
	badge: MessagesBadge | undefined,
	scope: MessagesBadgeScope,
	service: MessagesServiceSettings,
): MessagesBadgeState {
	if (!badge) return { count: 0, dot: false };
	if (scope === "all") {
		return { count: badge.direct + badge.indirect, dot: false };
	}
	return {
		count: badge.direct,
		dot: badge.indirect > 0 && !MESSAGES_SERVICES[service.id].mutedAsIndirect,
	};
}

export function messagesBadgeState(
	settings: MessagesSettings,
	badges: Record<MessagesInstanceKey, MessagesBadge | undefined>,
): MessagesBadgeState {
	let count = 0;
	let dot = false;
	for (const service of settings.services) {
		if (!service.enabled) continue;
		const state = serviceBadge(
			badges[serviceKey(service)],
			settings.badgeScope,
			service,
		);
		count += state.count;
		dot ||= state.dot;
	}
	return { count, dot };
}
