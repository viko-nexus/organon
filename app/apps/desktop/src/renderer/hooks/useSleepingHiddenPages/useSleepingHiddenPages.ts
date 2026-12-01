import { useRef } from "react";
import { useNow } from "renderer/hooks/useNow";
import { useSettings } from "renderer/stores/settings";
import { hiddenPagesAsleep } from "./hiddenPagesAsleep";

const NONE: ReadonlySet<string> = new Set();

/** Web pages among `ids` hidden long enough to unload; none when pages are kept loaded. */
export function useSleepingHiddenPages(
	ids: readonly string[],
	shownId: string | null,
): ReadonlySet<string> {
	const keepLoaded = useSettings((s) => s.keepHiddenPagesLoaded);
	const hiddenSince = useRef(new Map<string, number>());
	const watching = !keepLoaded && ids.some((id) => id !== shownId);
	const now = useNow(60_000, watching);
	if (keepLoaded) return NONE;
	return hiddenPagesAsleep(hiddenSince.current, ids, shownId, now.getTime());
}
