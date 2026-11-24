import { Trans, useLingui } from "@lingui/react/macro";
import { formatRelativeTime } from "@organon/i18n/format";
import {
	HoverCard,
	HoverCardContent,
	HoverCardTrigger,
} from "@organon/ui/hover-card";
import { cn } from "@organon/ui/utils";
import { LuGauge } from "react-icons/lu";
import {
	getPresetIcon,
	useIsDarkTheme,
} from "renderer/assets/app-icons/preset-icons";
import { QuotaWindowRow } from "renderer/components/QuotaWindowRow";
import { QUOTA_AGENT_LABELS } from "renderer/utils/usage/quotaAgentLabels";
import {
	formatQuotaPercent,
	type QuotaMeterTone,
	quotaLeftPercent,
	quotaMeterTone,
} from "renderer/utils/usage/quotaMeterTone";
import { isModelScopedWindow } from "../../utils/isModelScopedWindow";
import type { QuotaRingEntry } from "../../utils/selectQuotaRings";

// Sized to fit the 36px button: two tracks get a larger box, thinner
// strokes and a smaller glyph so the glyph clears the inner track.
const SINGLE_RING = { size: 30, stroke: 3, iconClassName: "size-3.5" };
const DOUBLE_RING = { size: 34, stroke: 2.5, iconClassName: "size-3" };
const RING_SPACING = 4.5;

const WINDOW_ROW_CLASS =
	"grid-cols-[fit-content(7rem)_minmax(2rem,1fr)_auto_auto] gap-2.5";

// The arc is what is left of the window: full when unused, green while there
// is room, amber and red as it runs out.
const RING_STROKE_CLASS: Record<QuotaMeterTone, string> = {
	normal: "stroke-emerald-500",
	warning: "stroke-amber-500",
	danger: "stroke-red-500",
};

export function QuotaRing({
	entry,
	onOpen,
	hoverCardSide,
}: {
	entry: QuotaRingEntry;
	onOpen: () => void;
	hoverCardSide: "right" | "top";
}) {
	const { t } = useLingui();
	const isDark = useIsDarkTheme();
	const { account, rings, stale } = entry;
	const label = QUOTA_AGENT_LABELS[account.agent];
	const icon = getPresetIcon(account.agent, isDark);
	const geometry = rings.length > 1 ? DOUBLE_RING : SINGLE_RING;
	const center = geometry.size / 2;
	const outerRadius = (geometry.size - geometry.stroke) / 2;
	const primaryWindows = account.windows.filter(
		(window) => !isModelScopedWindow(window),
	);
	const scopedWindows = account.windows.filter(isModelScopedWindow);
	const summary = rings
		.map(
			(ring) =>
				`${ring.label} ${formatQuotaPercent(quotaLeftPercent(ring.usedPercent))}`,
		)
		.join(", ");

	return (
		<HoverCard openDelay={0} closeDelay={80}>
			<HoverCardTrigger asChild>
				<button
					type="button"
					aria-label={t({
						message: `${label} quota left: ${summary}. Open usage settings`,
					})}
					onClick={onOpen}
					className={cn(
						"group relative flex size-9 items-center justify-center rounded-[10px] text-muted-foreground outline-none focus-visible:ring-1 focus-visible:ring-ring",
						stale && "opacity-50",
					)}
				>
					<svg
						viewBox={`0 0 ${geometry.size} ${geometry.size}`}
						width={geometry.size}
						height={geometry.size}
						className="-rotate-90"
						fill="none"
						aria-hidden="true"
					>
						{rings.map((ring, index) => {
							const radius = outerRadius - index * RING_SPACING;
							const left = quotaLeftPercent(ring.usedPercent);
							return (
								<g key={ring.id}>
									<circle
										cx={center}
										cy={center}
										r={radius}
										strokeWidth={geometry.stroke}
										// Used up: the whole track turns red instead of going blank.
										className={
											left === 0
												? "stroke-red-500 opacity-50"
												: "stroke-current opacity-15"
										}
									/>
									{left > 0 && (
										<circle
											cx={center}
											cy={center}
											r={radius}
											strokeWidth={geometry.stroke}
											strokeLinecap="round"
											pathLength={100}
											strokeDasharray={`${left} 100`}
											className={cn(
												"transition-[stroke-dasharray,stroke] duration-500 motion-reduce:transition-none",
												RING_STROKE_CLASS[quotaMeterTone(ring.usedPercent)],
											)}
										/>
									)}
								</g>
							);
						})}
					</svg>
					{icon && (
						<img
							src={icon}
							alt=""
							className={cn("absolute object-contain", geometry.iconClassName)}
						/>
					)}
				</button>
			</HoverCardTrigger>
			<HoverCardContent
				side={hoverCardSide}
				align={hoverCardSide === "right" ? "end" : "start"}
				sideOffset={10}
				className="w-80 rounded-lg p-0 duration-100"
			>
				<div className="flex items-center gap-2 border-b px-3 py-2 text-[13px] font-semibold">
					<LuGauge className="size-4 text-muted-foreground" aria-hidden />
					{t({ message: "Usage" })}
				</div>
				<div className="flex items-center gap-2 px-3 pt-2.5">
					{icon && <img src={icon} alt="" className="size-4 object-contain" />}
					<span className="truncate text-[13px] font-semibold">{label}</span>
					{account.plan && (
						<span className="ml-auto rounded bg-muted px-1.5 py-0.5 text-[9px] font-medium uppercase leading-none tracking-wide text-muted-foreground">
							{account.plan}
						</span>
					)}
				</div>
				{stale && (
					<div className="px-3 pt-1.5 text-[11px] text-muted-foreground">
						{account.agent === "agy" ? (
							<Trans>Last reading. Refreshes when Antigravity next runs.</Trans>
						) : account.agent === "opencode" ? (
							<Trans>Refreshes when OpenCode next runs.</Trans>
						) : (
							<Trans>Refreshes when Claude Code next runs.</Trans>
						)}{" "}
						<span className="whitespace-nowrap">
							({formatRelativeTime(new Date(account.fetchedAt))})
						</span>
					</div>
				)}
				<div className="space-y-2 px-3 py-2.5">
					{primaryWindows.map((window) => (
						<QuotaWindowRow
							key={window.id}
							window={window}
							className={WINDOW_ROW_CLASS}
						/>
					))}
				</div>
				{scopedWindows.length > 0 && (
					<div className="space-y-2 border-t px-3 py-2.5">
						{scopedWindows.map((window) => (
							<QuotaWindowRow
								key={window.id}
								window={window}
								className={WINDOW_ROW_CLASS}
							/>
						))}
					</div>
				)}
			</HoverCardContent>
		</HoverCard>
	);
}
