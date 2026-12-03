import { useLingui } from "@lingui/react/macro";
import { Label } from "@organon/ui/label";
import { Switch } from "@organon/ui/switch";
import { LuArrowDown, LuArrowUp } from "react-icons/lu";
import { useV2UserPreferences } from "renderer/hooks/useV2UserPreferences";
import { useProviderEntries } from "renderer/routes/_authenticated/hooks/useProviderEntries";
import { HighlightText } from "renderer/routes/_authenticated/settings/components/HighlightText";
import { useSettingsSearchQuery } from "renderer/stores/settings-state";

/** The one provider list: a new chat starts on its first entry with quota, and moves down it at a limit. */
export function ProviderFallbackSetting({
	hostUrl,
}: {
	hostUrl: string | null;
}) {
	const { t } = useLingui();
	const searchQuery = useSettingsSearchQuery();
	const { preferences, setChatProviderFallback } = useV2UserPreferences();
	const fallback = preferences.chatProviderFallback;
	const { entries } = useProviderEntries(hostUrl);
	const move = (index: number, by: -1 | 1) => {
		const order = entries.map((entry) => entry.key);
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
					{entries.map(({ key, label }, index) => {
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
									disabled={index === entries.length - 1}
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
