import { Trans, useLingui } from "@lingui/react/macro";
import { formatCompactNumber } from "@organon/i18n/format";
import { cn } from "@organon/ui/utils";
import { Clock, X } from "lucide-react";
import { PILL_TRIGGER_CLASS } from "renderer/routes/_authenticated/components/AgentComposer/constants";

/**
 * A large chat left idle near the end of its prompt cache: after it expires,
 * the next message re-reads the whole context at full price.
 */
export function CacheGuardNotice({
	minutesLeft,
	contextUsed,
	onCompact,
	onContinueInNewChat,
	onDismiss,
}: {
	minutesLeft: number;
	contextUsed: number;
	onCompact?: () => void;
	onContinueInNewChat?: () => void;
	onDismiss: () => void;
}) {
	const { t } = useLingui();
	const tokens = formatCompactNumber(contextUsed);
	return (
		<div
			className="flex flex-wrap items-center gap-x-3 gap-y-1 py-2 pr-2 pl-3"
			data-cache-guard
		>
			<span className="flex size-7 shrink-0 items-center justify-center rounded-full bg-amber-400/15 text-amber-400">
				<Clock className="size-4" />
			</span>
			<div className="min-w-48 flex-1 font-sans">
				<div className="truncate font-medium text-[13px] text-foreground">
					{t({ message: `Chat cache expires in ${minutesLeft} min` })}
				</div>
				<div className="truncate text-[12px] text-muted-foreground">
					{t({
						message: `After that, the next message re-reads ${tokens} tokens at full price.`,
					})}
				</div>
			</div>
			<div className="ml-auto flex flex-wrap items-center justify-end gap-0.5">
				{onCompact && (
					<button
						className={PILL_TRIGGER_CLASS}
						onClick={onCompact}
						type="button"
					>
						<Trans>Compact now</Trans>
					</button>
				)}
				{onContinueInNewChat && (
					<button
						className={PILL_TRIGGER_CLASS}
						onClick={onContinueInNewChat}
						type="button"
					>
						<Trans>Continue without a summary</Trans>
					</button>
				)}
				<button
					aria-label={t({ message: "Dismiss" })}
					className={cn(PILL_TRIGGER_CLASS, "px-1.5")}
					onClick={onDismiss}
					type="button"
				>
					<X className="size-3.5" />
				</button>
			</div>
		</div>
	);
}
