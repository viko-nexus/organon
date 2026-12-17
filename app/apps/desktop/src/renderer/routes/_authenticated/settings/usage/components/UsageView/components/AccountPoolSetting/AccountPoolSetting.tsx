import { Trans, useLingui } from "@lingui/react/macro";
import { Label } from "@organon/ui/label";
import {
	Select,
	SelectContent,
	SelectItem,
	SelectTrigger,
	SelectValue,
} from "@organon/ui/select";
import { Switch } from "@organon/ui/switch";
import type { AccountPool } from "../../../../hooks/useAccountPool";

/** Whether a provider's chats share its accounts, and how, after OpenBot's. */
export function AccountPoolSetting({
	pool,
	isSaving,
	onChange,
}: {
	pool: AccountPool;
	isSaving: boolean;
	onChange: (pool: AccountPool) => void;
}) {
	const { t } = useLingui();
	const id = `account-pool-${pool.provider}`;
	return (
		<div className="flex flex-col gap-3 rounded-lg border bg-card/40 p-3">
			<div className="flex items-center justify-between gap-6">
				<div className="min-w-0 flex-1 space-y-0.5">
					<Label htmlFor={id} className="text-xs font-medium">
						<Trans>Pool accounts</Trans>
					</Label>
					<p className="text-[11px] text-muted-foreground">
						{pool.strategy === "spread" ? (
							<Trans>
								Chats spread over the accounts with the most usage left. A chat
								changes accounts only when another account has much more room.
							</Trans>
						) : (
							<Trans>
								Chats use one account until it nears a usage limit, then the
								account whose limit resets first.
							</Trans>
						)}{" "}
						<Trans>Terminals keep using the default account.</Trans>
					</p>
				</div>
				<Switch
					id={id}
					checked={pool.enabled}
					disabled={isSaving}
					onCheckedChange={(enabled) => onChange({ ...pool, enabled })}
				/>
			</div>
			{pool.enabled && (
				<div className="flex items-center justify-between gap-6">
					<Label htmlFor={`${id}-strategy`} className="text-xs font-medium">
						<Trans>Use accounts</Trans>
					</Label>
					<Select
						value={pool.strategy}
						disabled={isSaving}
						onValueChange={(strategy) =>
							onChange({
								...pool,
								strategy: strategy as AccountPool["strategy"],
							})
						}
					>
						<SelectTrigger
							id={`${id}-strategy`}
							size="sm"
							className="w-[140px] text-xs"
						>
							<SelectValue />
						</SelectTrigger>
						<SelectContent>
							<SelectItem value="fillFirst">
								{t({ message: "Fill first" })}
							</SelectItem>
							<SelectItem value="spread">{t({ message: "Spread" })}</SelectItem>
						</SelectContent>
					</Select>
				</div>
			)}
		</div>
	);
}
