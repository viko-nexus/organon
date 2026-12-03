import type {
	FeatureEventData,
	FeatureEventName,
} from "@organon/shared/feature-events";
import { useEffect, useRef } from "react";
import { electronTrpcClient } from "renderer/lib/trpc-client";

/** Kept in `~/.organon/events.jsonl` on this Mac, for tracking and analysis. */
export function recordFeatureEvent(
	event: FeatureEventName,
	data: FeatureEventData = {},
): void {
	void electronTrpcClient.featureEvents.record
		.mutate({ event, data })
		.catch(() => {});
}

// Keys already recorded in this window, so a remounted pane does not log twice.
const recorded = new Set<string>();
const MAX_RECORDED = 1000;

/** Records `event` once per distinct non-null `key` in this window. */
export function useRecordFeatureEventOnce(
	key: string | null,
	event: FeatureEventName,
	data: FeatureEventData,
): void {
	const dataRef = useRef(data);
	dataRef.current = data;
	useEffect(() => {
		if (key === null) return;
		const id = `${event}:${key}`;
		if (recorded.has(id)) return;
		if (recorded.size >= MAX_RECORDED) recorded.clear();
		recorded.add(id);
		recordFeatureEvent(event, dataRef.current);
	}, [key, event]);
}
