import { useLingui } from "@lingui/react/macro";
import {
	formatResetIn,
	formatResetLabel,
} from "@organon/chat-ui/utils/formatResetIn";
import { useNow } from "@organon/ui/hooks/use-now";
import { cn } from "@organon/ui/utils";
import type { UsageQuotaWindow } from "renderer/hooks/host-service/useHostUsageQuota";
import {
	formatQuotaPercent,
	QUOTA_LEFT_FILL_CLASS,
	QUOTA_LEFT_TEXT_CLASS,
	quotaLeftPercent,
	quotaMeterTone,
} from "renderer/utils/usage/quotaMeterTone";
import { quotaTimeLeftPercent } from "renderer/utils/usage/quotaWindowPace";

export function QuotaWindowRow({
	window,
	className,
}: {
	window: UsageQuotaWindow;
	className?: string;
}) {
	const { t } = useLingui();
	const now = useNow(60_000);
	const left = quotaLeftPercent(window.usedPercent);
	const tone = quotaMeterTone(window.usedPercent);
	const timeLeft = quotaTimeLeftPercent(window, now.getTime());
	const known = Number.isFinite(left);
	return (
		<div
			className={cn(
				"grid grid-cols-[fit-content(9rem)_minmax(2rem,1fr)_auto_auto] items-center gap-2",
				className,
			)}
		>
			<span className="truncate text-[11px] text-muted-foreground">
				{window.label}
			</span>
			<div className="relative h-1 w-full rounded-full bg-muted">
				{known && left > 0 && (
					<div
						className={cn("h-full rounded-full", QUOTA_LEFT_FILL_CLASS[tone])}
						style={{ width: `${left}%` }}
					/>
				)}
				{timeLeft !== null && (
					// The time still to run: a bar shorter than this tick is running
					// out before the reset.
					<div
						aria-hidden
						className="absolute top-1/2 h-2.5 w-0.5 -translate-x-1/2 -translate-y-1/2 rounded-full bg-foreground"
						style={{ left: `${timeLeft}%` }}
					/>
				)}
			</div>
			<span
				className={cn(
					"whitespace-nowrap text-right text-[11px] font-semibold tabular-nums",
					QUOTA_LEFT_TEXT_CLASS[tone],
				)}
			>
				{known ? t({ message: `${formatQuotaPercent(left)} left` }) : ""}
			</span>
			<span
				className="whitespace-nowrap text-right text-[11px] text-muted-foreground tabular-nums"
				title={
					window.resetsAt ? formatResetLabel(window.resetsAt, now) : undefined
				}
			>
				{window.resetsAt ? formatResetIn(window.resetsAt, now) : ""}
			</span>
		</div>
	);
}
