import type { Item, KnownItem } from "@organon/chat/protocol";
import { isKnownItem } from "@organon/chat/protocol";

type RowKind = KnownItem["kind"] | "unknown";

export function rowKindForItem(item: Item): RowKind {
	return isKnownItem(item) ? item.kind : "unknown";
}
