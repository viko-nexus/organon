import type { StoredItem } from "@organon/chat/core";
import { hasUserMessage } from "@organon/chat-ui/utils/hasUserMessage";
import { useEffect, useMemo } from "react";

export function useLaunchPromptDelivered(
	items: ReadonlyMap<string, StoredItem>,
	onDelivered: (() => void) | undefined,
) {
	const delivered = useMemo(() => hasUserMessage(items), [items]);
	useEffect(() => {
		if (delivered) onDelivered?.();
	}, [delivered, onDelivered]);
}
