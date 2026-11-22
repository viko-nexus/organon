import type { MessagesInstanceRuntime } from "renderer/stores/messages-runtime";
import type { MessagesInstanceKey } from "shared/messages/catalog";
import {
	decideMessagesRuntime,
	type RuntimeAction,
} from "shared/messages/runtime-policy";
import { type MessagesSettings, serviceKey } from "shared/messages/settings";
import { type MessagesBadgeState, serviceBadge } from "shared/messages/unread";

const MINUTE = 60_000;

const hasVisibleUnread = (badge: MessagesBadgeState) =>
	badge.count > 0 || badge.dot;

export function planRuntimeActions(input: {
	settings: MessagesSettings;
	instances: Record<MessagesInstanceKey, MessagesInstanceRuntime | undefined>;
	loadedKeys: ReadonlySet<MessagesInstanceKey>;
	shownKey: MessagesInstanceKey | null;
	now: number;
	returnedAt?: number | null;
}): { key: MessagesInstanceKey; action: Exclude<RuntimeAction, null> }[] {
	const plan: { key: MessagesInstanceKey; action: "load" | "sleep" }[] = [];
	for (const service of input.settings.services) {
		const key = serviceKey(service);
		const runtime = input.instances[key];
		const action = decideMessagesRuntime({
			enabled: service.enabled,
			mode: service.mode,
			loaded: input.loadedKeys.has(key),
			shown: input.shownKey === key,
			now: input.now,
			activeSince: runtime?.activeSince ?? null,
			sleptAt: runtime?.sleptAt ?? null,
			backgroundWake: runtime?.backgroundWake ?? false,
			sleepAfterMs: input.settings.sleepAfterMinutes * MINUTE,
			wakeEveryMs: input.settings.wakeEveryMinutes * MINUTE,
			hasUnread: hasVisibleUnread(
				serviceBadge(runtime?.badge, input.settings.badgeScope, service),
			),
			returnedAt: input.returnedAt ?? null,
		});
		if (action) plan.push({ key, action });
	}
	const known = new Set(input.settings.services.map(serviceKey));
	for (const key of input.loadedKeys) {
		if (!known.has(key)) plan.push({ key, action: "sleep" });
	}
	return plan;
}
