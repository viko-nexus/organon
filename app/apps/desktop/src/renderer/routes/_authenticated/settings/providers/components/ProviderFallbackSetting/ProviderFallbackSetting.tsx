import { useLingui } from "@lingui/react/macro";
import { Label } from "@organon/ui/label";
import { Switch } from "@organon/ui/switch";
import { LuArrowDown, LuArrowUp } from "react-icons/lu";
import { useHostUsageQuota } from "renderer/hooks/host-service/useHostUsageQuota";
import { useV2UserPreferences } from "renderer/hooks/useV2UserPreferences";
import { HighlightText } from "renderer/routes/_authenticated/settings/components/HighlightText";
import {
	expandFallbackOrder,
	fallbackAccountKey,
	switchableAccounts,
} from "renderer/routes/_authenticated/utils/fallbackOrder";
import { useSettingsSearchQuery } from "renderer/stores/settings-state";

const PROVIDER_LABELS: Record<string, string> = {
	claude: "Claude",
	codex: "Codex",
	"9router": "9Router",
	agy: "Antigravity",
};

/** When a chat's provider hits its usage limit, it continues on the next one here. */
export function ProviderFallbackSetting({
	hostUrl,
}: {
	hostUrl: string | null;
}) {
	const { t } = useLingui();
	const searchQuery = useSettingsSearchQuery();
	const { preferences, setChatProviderFallback } = useV2UserPreferences();
	const fallback = preferences.chatProviderFallback;
	const accounts = switchableAccounts(useHostUsageQuota(hostUrl).data ?? []);
	const shownOrder = expandFallbackOrder(fallback.order, accounts);
	const labelOf = (key: string) => {
		const at = key.indexOf(":");
		if (at < 0) return PROVIDER_LABELS[key] ?? key;
		const agent = key.slice(0, at);
		const account = accounts.find((entry) => fallbackAccountKey(entry) === key);
		const name =
			account?.email ??
			account?.sourceLabel ??
			(key.slice(at + 1) || t({ message: "Default" }));
		return `${PROVIDER_LABELS[agent] ?? agent} · ${name}`;
	};
	const move = (index: number, by: -1 | 1) => {
		const order = [...shownOrder];
		const [key] = order.splice(index, 1);
		if (!key) return;
		order.splice(index + by, 0, key);
		setChatProviderFallback({ ...fallback, order });
	};

	return (
		<div className="space-y-2">
			<div className="flex items-center justify-between gap-6">
				<div className="min-w-0 flex-1 space-y-0.5">
					<Label htmlFor="provider-fallback" className="text-sm font-medium">
						<HighlightText
							text={t({ message: "Switch provider at a usage limit" })}
							query={searchQuery}
						/>
					</Label>
					<p className="text-xs text-muted-foreground">
						<HighlightText
							text={t({
								message:
									"A chat that hits its provider's usage limit continues on the next provider in this list that still has quota, with the conversation so far.",
							})}
							query={searchQuery}
						/>
					</p>
				</div>
				<Switch
					id="provider-fallback"
					checked={fallback.enabled}
					onCheckedChange={(enabled) =>
						setChatProviderFallback({ ...fallback, enabled })
					}
				/>
			</div>
			{fallback.enabled && (
				<ol className="space-y-1">
					{shownOrder.map((key, index) => {
						const label = labelOf(key);
						return (
							<li
								key={key}
								className="flex items-center gap-2 rounded-md border border-border px-2 py-1 text-sm"
							>
								<span className="w-4 text-xs text-muted-foreground tabular-nums">
									{index + 1}
								</span>
								<span className="flex-1">{label}</span>
								<button
									type="button"
									aria-label={t({ message: `Move ${label} up` })}
									disabled={index === 0}
									onClick={() => move(index, -1)}
									className="flex size-6 items-center justify-center rounded text-muted-foreground hover:bg-fill-hover disabled:opacity-40"
								>
									<LuArrowUp className="size-3.5" />
								</button>
								<button
									type="button"
									aria-label={t({ message: `Move ${label} down` })}
									disabled={index === shownOrder.length - 1}
									onClick={() => move(index, 1)}
									className="flex size-6 items-center justify-center rounded text-muted-foreground hover:bg-fill-hover disabled:opacity-40"
								>
									<LuArrowDown className="size-3.5" />
								</button>
							</li>
						);
					})}
				</ol>
			)}
		</div>
	);
}
