import { useCallback } from "react";
import type { LinkAction, ModifierEvent, TierMode } from "../types";
import { usePolicy } from "./policy";

export type UrlLinkAction = (
	event: ModifierEvent,
	url: string,
) => LinkAction | null;

export function useUrlLinkAction(mode: TierMode): UrlLinkAction {
	const { getAction } = usePolicy("urlLinks", "url", mode);
	return useCallback((event) => getAction(event), [getAction]);
}
