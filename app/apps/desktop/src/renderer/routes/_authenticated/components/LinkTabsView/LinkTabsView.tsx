import { cn } from "@organon/ui/utils";
import {
	type LinkSource,
	useLinkBrowserStore,
} from "renderer/stores/link-browser";
import { LinkPage } from "../LinkPage/LinkPage";

/**
 * The link tabs' pages, laid over the page's content. Every tab stays loaded;
 * only the active one is visible, and none while the page's own tab is.
 */
export function LinkTabsView({ source }: { source: LinkSource }) {
	const { tabs, active } = useLinkBrowserStore((state) => state.tabs[source]);
	const setTabTitle = useLinkBrowserStore((state) => state.setTabTitle);
	if (tabs.length === 0) return null;
	return (
		<>
			{tabs.map((tab) => (
				<div
					key={tab.id}
					className={cn(
						"absolute inset-0 z-10 bg-background",
						tab.id !== active && "invisible pointer-events-none",
					)}
				>
					<LinkPage
						url={tab.url}
						onTitle={(title) => setTabTitle(source, tab.id, title)}
					/>
				</div>
			))}
		</>
	);
}
