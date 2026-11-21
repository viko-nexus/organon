import { QuotaWindowRow } from "renderer/components/QuotaWindowRow";
import type { NineRouterAccountUsage } from "shared/nine-router";

/** One account logged in to 9Router, with the quota its provider reports. */
export function NineRouterAccountCard({
	account,
	hideEmails,
}: {
	account: NineRouterAccountUsage;
	hideEmails: boolean;
}) {
	const label =
		hideEmails && account.label.includes("@")
			? account.providerLabel
			: account.label;
	return (
		<div className="rounded-lg border px-3 py-2">
			<div className="flex items-center gap-1.5">
				<span className="truncate text-xs font-medium">{label}</span>
				{/* Claude reports its plan as "Claude Code", the provider's own name. */}
				{account.plan &&
					account.plan.toLowerCase() !==
						account.providerLabel.toLowerCase() && (
						<span className="shrink-0 rounded bg-muted px-1 py-px text-[9px] uppercase tracking-wide text-muted-foreground">
							{account.plan}
						</span>
					)}
				<span className="ml-auto shrink-0 text-[10px] text-muted-foreground">
					{account.providerLabel}
				</span>
			</div>
			{account.windows.length > 0 ? (
				<div className="mt-2 flex flex-col gap-1.5">
					{account.windows.map((window) => (
						<QuotaWindowRow
							key={window.id}
							window={{
								...window,
								resetsAt: window.resetsAt ? new Date(window.resetsAt) : null,
							}}
						/>
					))}
				</div>
			) : (
				account.message && (
					<p className="mt-1.5 text-[11px] text-muted-foreground">
						{account.message}
					</p>
				)
			)}
		</div>
	);
}
