import { useLingui } from "@lingui/react/macro";
import { Label } from "@organon/ui/label";
import { Switch } from "@organon/ui/switch";
import { HighlightText } from "renderer/routes/_authenticated/settings/components/HighlightText";
import { useSettings } from "renderer/stores/settings";
import { useSettingsSearchQuery } from "renderer/stores/settings-state";

/** Web pages out of sight for 10 minutes are unloaded unless this is on. */
export function KeepPagesLoadedSetting() {
	const { t } = useLingui();
	const searchQuery = useSettingsSearchQuery();
	const keepLoaded = useSettings((s) => s.keepHiddenPagesLoaded);
	const update = useSettings((s) => s.update);

	return (
		<div className="flex items-center justify-between gap-6">
			<div className="min-w-0 flex-1 space-y-0.5">
				<Label htmlFor="keep-pages-loaded" className="text-sm font-medium">
					<HighlightText
						text={t({ message: "Keep hidden pages loaded" })}
						query={searchQuery}
					/>
				</Label>
				<p className="text-xs text-muted-foreground">
					<HighlightText
						text={t({
							message:
								"Off: browser tabs and links opened from Mail or Messages unload after 10 minutes out of sight, and reload when shown. Messages services follow their own mode.",
						})}
						query={searchQuery}
					/>
				</p>
			</div>
			<Switch
				id="keep-pages-loaded"
				checked={keepLoaded}
				onCheckedChange={(checked) => update("keepHiddenPagesLoaded", checked)}
			/>
		</div>
	);
}
