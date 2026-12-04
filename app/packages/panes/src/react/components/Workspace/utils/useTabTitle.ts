import { useCallback, useMemo, useSyncExternalStore } from "react";
import type { Pane, Tab } from "../../../../types";
import type { PaneRegistry, PaneTitleSource } from "../../../types";
import { pickTabTitlePane } from "./resolveTabTitle";

const noopUnsubscribe = () => {};
const noopSubscribe = () => noopUnsubscribe;
const undefinedSnapshot = () => undefined;

/**
 * Live title from a pane's registry-defined titleSource. Always calls a
 * single useSyncExternalStore so kind changes (active-pane swap, replacePane)
 * don't violate rules of hooks.
 */
function useReactivePaneTitle<TData>(
	pane: Pane<TData> | undefined,
	registry: PaneRegistry<TData>,
): string | undefined {
	const source: PaneTitleSource | undefined = useMemo(
		() => (pane ? registry[pane.kind]?.titleSource?.(pane) : undefined),
		[pane, registry],
	);
	const subscribe = useCallback(
		(callback: () => void) => source?.subscribe(callback) ?? noopUnsubscribe,
		[source],
	);
	const getSnapshot = useCallback(() => source?.getSnapshot(), [source]);
	return useSyncExternalStore(
		source ? subscribe : noopSubscribe,
		source ? getSnapshot : undefinedSnapshot,
	);
}

export interface TabTitle {
	title: string;
	tooltip: string;
}

export function resolveLiveTabTitle<TData>(
	tab: Tab<TData>,
	tabs: Tab<TData>[],
	registry: PaneRegistry<TData>,
	liveTitle: string | undefined,
): TabTitle {
	const titlePane = pickTabTitlePane(tab);
	const definition = titlePane ? registry[titlePane.kind] : undefined;
	const live = liveTitle?.trim() || undefined;
	const liveInTooltip = definition?.liveTitleInTooltip ? live : undefined;
	const title =
		(titlePane && definition?.getDisplayTitle?.(titlePane)) ||
		tab.titleOverride ||
		titlePane?.titleOverride ||
		(liveInTooltip ? undefined : live) ||
		(titlePane && definition?.getTitle?.(titlePane)) ||
		`Tab ${tabs.indexOf(tab) + 1}`;
	return { title, tooltip: liveInTooltip ?? title };
}

/**
 * Reactive tab title. Precedence:
 *
 *   registry.getDisplayTitle(pane)
 *   tab.titleOverride
 *   pane.titleOverride           (only/active pane)
 *   pane.titleSource (live)      (only/active pane, unless liveTitleInTooltip)
 *   registry.getTitle(pane)      (only/active pane)
 *   "Tab N"
 */
export function useTabTitle<TData>(
	tab: Tab<TData>,
	tabs: Tab<TData>[],
	registry: PaneRegistry<TData>,
): TabTitle {
	const liveTitle = useReactivePaneTitle(pickTabTitlePane(tab), registry);
	return resolveLiveTabTitle(tab, tabs, registry, liveTitle);
}
