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

/** Records `event` each time `key` turns to a new non-null value. */
export function useRecordFeatureEventOnce(
	key: string | null,
	event: FeatureEventName,
	data: FeatureEventData,
): void {
	const dataRef = useRef(data);
	dataRef.current = data;
	useEffect(() => {
		if (key !== null) recordFeatureEvent(event, dataRef.current);
	}, [key, event]);
}
