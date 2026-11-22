import { useLingui } from "@lingui/react/macro";
import { cn } from "@organon/ui/utils";
import { LuGlobe, LuX } from "react-icons/lu";
import {
	type LinkSource,
	useLinkBrowserStore,
} from "renderer/stores/link-browser";

function hostOf(url: string): string {
	try {
		return new URL(url).host;
	} catch {
		return url;
	}
}

/**
 * The page header's tabs: the page itself first, then each link opened from
 * it. With no link open it shows the page's own label only.
 */
export function LinkTabsBar({
	source,
	home,
}: {
	source: LinkSource;
	home: React.ReactNode;
}) {
	const { t } = useLingui();
	const { tabs, active } = useLinkBrowserStore((state) => state.tabs[source]);
	const showTab = useLinkBrowserStore((state) => state.showTab);
	const closeTab = useLinkBrowserStore((state) => state.closeTab);
	if (tabs.length === 0) return <>{home}</>;
	const tabClass = (isActive: boolean) =>
		cn(
			"flex h-7 min-w-0 items-center gap-1.5 rounded-md px-2 text-sm transition-colors",
			isActive
				? "bg-fill-selected font-medium text-foreground"
				: "text-muted-foreground hover:bg-fill-hover",
		);
	return (
		<div role="tablist" className="flex min-w-0 items-center gap-1">
			<button
				type="button"
				role="tab"
				aria-selected={active === null}
				onClick={() => showTab(source, null)}
				className={cn(tabClass(active === null), "shrink-0")}
			>
				{home}
			</button>
			{tabs.map((tab) => {
				const label = tab.title || hostOf(tab.url);
				return (
					<div
						key={tab.id}
						className={cn(tabClass(active === tab.id), "max-w-56 pr-1")}
					>
						<button
							type="button"
							role="tab"
							aria-selected={active === tab.id}
							title={tab.url}
							onClick={() => showTab(source, tab.id)}
							className="flex min-w-0 items-center gap-1.5"
						>
							<LuGlobe className="size-3.5 shrink-0 opacity-70" />
							<span className="truncate">{label}</span>
						</button>
						<button
							type="button"
							aria-label={t({ message: `Close ${label}` })}
							onClick={() => closeTab(source, tab.id)}
							className="flex size-5 shrink-0 items-center justify-center rounded text-muted-foreground hover:bg-fill-hover hover:text-foreground"
						>
							<LuX className="size-3" />
						</button>
					</div>
				);
			})}
		</div>
	);
}
