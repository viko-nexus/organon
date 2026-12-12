import { useLingui } from "@lingui/react/macro";
import { formatDateTime } from "@organon/i18n/format";
import type { ChatMove } from "../../../../../../types";

const SHOWN = 3;

/**
 * OpenBot's model-switch markers: one quiet, centred line per move with its time, the newest
 * three, between the earlier chat and this one.
 */
export function MoveNotices({ moves }: { moves: readonly ChatMove[] }) {
	const { t } = useLingui();
	if (moves.length === 0) return null;
	return (
		<ol
			aria-label={t({ message: "Provider switches" })}
			className="shrink-0 py-1"
		>
			{moves.slice(-SHOWN).map((move, index) => {
				const { to } = move;
				return (
					<li
						// Moves are only appended, so the position is stable.
						// biome-ignore lint/suspicious/noArrayIndexKey: append-only list
						key={index}
						className="flex justify-center gap-2 px-4 py-0.5 text-center text-xs text-muted-foreground"
					>
						<span>
							{move.reason === "usage_limit"
								? t({ message: `Usage limit reached. Switched to ${to}.` })
								: t({ message: `Switched to ${to}.` })}
						</span>
						{move.at !== undefined && (
							<time
								dateTime={new Date(move.at).toISOString()}
								className="shrink-0 tabular-nums"
							>
								{formatDateTime(move.at, {
									hour: "numeric",
									minute: "2-digit",
								})}
							</time>
						)}
					</li>
				);
			})}
		</ol>
	);
}
