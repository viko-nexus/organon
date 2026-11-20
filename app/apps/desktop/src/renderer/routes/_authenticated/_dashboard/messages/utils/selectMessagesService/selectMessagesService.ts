import type { MessagesInstanceKey } from "shared/messages/catalog";
import {
	type MessagesServiceSettings,
	serviceKey,
} from "shared/messages/settings";

export function selectMessagesService(
	services: MessagesServiceSettings[],
	requestedKey: MessagesInstanceKey | null,
	lastKey: MessagesInstanceKey | null,
): MessagesInstanceKey | null {
	const enabledKeys = services
		.filter((service) => service.enabled)
		.map(serviceKey);
	for (const key of [requestedKey, lastKey]) {
		if (key && enabledKeys.includes(key)) return key;
	}
	return enabledKeys[0] ?? null;
}
