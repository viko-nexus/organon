import { useLingui } from "@lingui/react/macro";
import { cn } from "@organon/ui/utils";
import { useNavigate } from "@tanstack/react-router";
import { useLayoutEffect, useRef, useState } from "react";
import {
	LuChevronDown,
	LuChevronLeft,
	LuChevronRight,
	LuChevronUp,
} from "react-icons/lu";
import { useHostUsageQuota } from "renderer/hooks/host-service/useHostUsageQuota";
import { useV2AgentConfigs } from "renderer/hooks/useV2AgentConfigs";
import { useV2UserPreferences } from "renderer/hooks/useV2UserPreferences";
import { electronTrpc } from "renderer/lib/electron-trpc";
import { useLocalHostService } from "renderer/routes/_authenticated/providers/LocalHostServiceProvider/LocalHostServiceProvider";
import { providerEntries } from "renderer/routes/_authenticated/utils/providerEntries";
import { useSettings } from "renderer/stores/settings";
import { nineRouterAgentServerUrl } from "shared/nine-router";
import { QuotaRing } from "./components/QuotaRing";
import { ringPage, ringsThatFitInRow } from "./utils/ringPage";
import { selectQuotaRings } from "./utils/selectQuotaRings";

const NINE_ROUTER_REFETCH_INTERVAL_MS = 5 * 60_000;
/** The ring groups the icon rail had room for before it paged them. */
const COLUMN_RINGS = 5;
const CHEVRON_CLASS =
	"flex shrink-0 items-center justify-center rounded text-muted-foreground hover:bg-fill-hover hover:text-foreground";

export function QuotaRings({
	hoverCardSide,
}: {
	hoverCardSide: "right" | "top";
}) {
	const { t } = useLingui();
	const navigate = useNavigate();
	// Cards open to the right where the rings stand in a column: the icon rail.
	const vertical = hoverCardSide === "right";
	const rowRef = useRef<HTMLDivElement>(null);
	const [rowWidth, setRowWidth] = useState(0);
	// The first ring shown, by key, so a new order keeps the same ring in view.
	const [startKey, setStartKey] = useState<string | null>(null);
	const { activeHostUrl } = useLocalHostService();
	const isShown = useSettings((s) => s.showQuotaRings);
	const { preferences } = useV2UserPreferences();
	const quota = useHostUsageQuota(isShown ? activeHostUrl : null);
	const { data: agentConfigs } = useV2AgentConfigs(
		isShown ? activeHostUrl : null,
	);
	const hasNineRouter = (agentConfigs ?? []).some((config) =>
		/9\s*router/i.test(config.label),
	);
	// Same input as Settings › Providers, so both read one cached result.
	const nineRouter = electronTrpc.nineRouter.usage.useQuery(
		{ agentUrl: nineRouterAgentServerUrl(agentConfigs ?? []) },
		{
			enabled: isShown && hasNineRouter,
			refetchInterval: NINE_ROUTER_REFETCH_INTERVAL_MS,
		},
	);
	const fallbackOrder = providerEntries({
		order: preferences.chatProviderFallback.order,
		accounts: quota.data ?? [],
		nineRouter:
			hasNineRouter && nineRouter.data?.state === "ok"
				? nineRouter.data.accounts
				: [],
		configs: agentConfigs ?? [],
	}).map((entry) => entry.key);
	const entries = isShown
		? selectQuotaRings(
				quota.data ?? [],
				hasNineRouter ? nineRouter.data : undefined,
				fallbackOrder,
			)
		: [];
	const hasRings = entries.length > 0;
	useLayoutEffect(() => {
		const row = rowRef.current;
		if (vertical || !row || !hasRings) return;
		setRowWidth(row.clientWidth);
		const observer = new ResizeObserver(() => setRowWidth(row.clientWidth));
		observer.observe(row);
		return () => observer.disconnect();
	}, [vertical, hasRings]);
	if (!hasRings) return null;
	const page = ringPage(
		entries.length,
		vertical ? COLUMN_RINGS : ringsThatFitInRow(rowWidth, entries.length),
		Math.max(
			0,
			entries.findIndex((entry) => entry.key === startKey),
		),
	);
	const paged = page.end - page.start < entries.length;
	const chevronClass = cn(CHEVRON_CLASS, vertical ? "h-4 w-9" : "h-9 w-4");
	const BackIcon = vertical ? LuChevronUp : LuChevronLeft;
	const ForwardIcon = vertical ? LuChevronDown : LuChevronRight;

	return (
		<div
			ref={rowRef}
			className={cn(
				"flex items-center",
				vertical ? "flex-col gap-1.5" : "w-full min-w-0 gap-0.5",
			)}
		>
			{paged && (
				<button
					type="button"
					aria-label={t({ message: "Previous" })}
					className={cn(chevronClass, page.start === 0 && "invisible")}
					onClick={() => setStartKey(entries[page.start - 1]?.key ?? null)}
				>
					<BackIcon className="size-3" />
				</button>
			)}
			{entries.slice(page.start, page.end).map((entry) => (
				<QuotaRing
					key={entry.key}
					entry={entry}
					hoverCardSide={hoverCardSide}
					onOpen={() =>
						navigate({
							to: "/settings/providers",
							search: entry.agent
								? { agent: entry.agent, accountKey: entry.key }
								: {},
						})
					}
				/>
			))}
			{paged && (
				<button
					type="button"
					aria-label={t({ message: "Next" })}
					className={cn(
						chevronClass,
						page.end === entries.length && "invisible",
					)}
					onClick={() => setStartKey(entries[page.start + 1]?.key ?? null)}
				>
					<ForwardIcon className="size-3" />
				</button>
			)}
		</div>
	);
}
