import type { StoredItem } from "@organon/chat/core";

export function hasUserMessage(items: ReadonlyMap<string, StoredItem>) {
	for (const { item } of items.values()) {
		if (item.kind === "user_message") return true;
	}
	return false;
}
