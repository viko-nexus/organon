import { useLingui } from "@lingui/react/macro";
import { Label } from "@organon/ui/label";
import { Switch } from "@organon/ui/switch";
import { useV2UserPreferences } from "renderer/hooks/useV2UserPreferences";
import { HighlightText } from "renderer/routes/_authenticated/settings/components/HighlightText";
import { useSettingsSearchQuery } from "renderer/stores/settings-state";

/** Turns the chat's greyed-out next-prompt suggestion on or off (D-71). */
export function PromptSuggestionsSetting() {
	const { t } = useLingui();
	const searchQuery = useSettingsSearchQuery();
	const { preferences, setChatPromptSuggestions } = useV2UserPreferences();

	return (
		<div className="flex items-center justify-between gap-6">
			<div className="min-w-0 flex-1 space-y-0.5">
				<Label htmlFor="prompt-suggestions" className="text-sm font-medium">
					<HighlightText
						text={t({ message: "Suggest the next prompt" })}
						query={searchQuery}
					/>
				</Label>
				<p className="text-xs text-muted-foreground">
					<HighlightText
						text={t({
							message:
								"After each reply, a small model suggests your next message. Press Tab to use it.",
						})}
						query={searchQuery}
					/>
				</p>
			</div>
			<Switch
				id="prompt-suggestions"
				checked={preferences.chatPromptSuggestions}
				onCheckedChange={setChatPromptSuggestions}
			/>
		</div>
	);
}
