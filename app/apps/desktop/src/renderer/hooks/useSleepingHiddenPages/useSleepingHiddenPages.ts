import { useNow } from "@organon/ui/hooks/use-now";
import { useRef } from "react";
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
	// Only re-renders on a tick; the time itself is read fresh, so a page just
	// hidden does not inherit a tick from hours ago.
	useNow(60_000, watching);
	if (keepLoaded) {
		hiddenSince.current.clear();
		return NONE;
	}
	return hiddenPagesAsleep(hiddenSince.current, ids, shownId, Date.now());
}
