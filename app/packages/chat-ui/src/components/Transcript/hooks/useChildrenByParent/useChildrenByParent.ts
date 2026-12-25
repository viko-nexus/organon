import type { SessionSnapshot } from "@organon/chat/core";
import { deriveChildrenByParent } from "@organon/chat/core";
import type { Item } from "@organon/chat/protocol";
import { useMemo, useRef } from "react";

export function useChildrenByParent(
	snapshot: SessionSnapshot,
): ReadonlyMap<string, readonly Item[]> {
	const previousRef = useRef<ReadonlyMap<string, readonly Item[]>>(new Map());
	const { items } = snapshot;
	return useMemo(() => {
		const next = deriveChildrenByParent({ items }, previousRef.current);
		previousRef.current = next;
		return next;
	}, [items]);
}
