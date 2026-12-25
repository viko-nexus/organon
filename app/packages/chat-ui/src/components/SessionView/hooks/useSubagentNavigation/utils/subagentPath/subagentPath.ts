import type { SessionSnapshot } from "@organon/chat/core";
import { subagentAncestors } from "@organon/chat/core";
import type { SubagentCrumb } from "@organon/chat-ui/ChatHost";

export function subagentPath(
	items: SessionSnapshot["items"],
	itemId: string,
	fallbackTitle: string,
): SubagentCrumb[] {
	return [...subagentAncestors(items, itemId)]
		.reverse()
		.map((item) => ({ id: item.id, title: item.title || fallbackTitle }));
}
