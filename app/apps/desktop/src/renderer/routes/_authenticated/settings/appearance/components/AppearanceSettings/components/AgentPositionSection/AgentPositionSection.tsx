import { Trans, useLingui } from "@lingui/react/macro";
import {
	Select,
	SelectContent,
	SelectItem,
	SelectTrigger,
	SelectValue,
} from "@organon/ui/select";
import { useV2UserPreferences } from "renderer/hooks/useV2UserPreferences";
import type { AgentAreaSide } from "renderer/routes/_authenticated/providers/CollectionsProvider/dashboardSidebarLocal/schema";
import { HighlightText } from "renderer/routes/_authenticated/settings/components/HighlightText";
import { useSettingsSearchQuery } from "renderer/stores/settings-state";

export function AgentPositionSection() {
	const { t } = useLingui();
	const { preferences, setAgentAreaSide } = useV2UserPreferences();
	const searchQuery = useSettingsSearchQuery();

	return (
		<div className="flex items-center justify-between gap-6 p-4">
			<div className="min-w-0 flex-1">
				<div className="text-sm font-medium">
					<HighlightText
						text={t({ message: "Agent position" })}
						query={searchQuery}
					/>
				</div>
				<div className="text-xs text-muted-foreground">
					<HighlightText
						text={t({
							message:
								"Where a workspace shows its terminals and chats. Files, changes and the browser take the other side.",
						})}
						query={searchQuery}
					/>
				</div>
			</div>
			<Select
				value={preferences.agentAreaSide}
				onValueChange={(value) => setAgentAreaSide(value as AgentAreaSide)}
			>
				<SelectTrigger
					size="sm"
					className="w-auto min-w-44 px-2"
					aria-label={t({ message: "Agent position" })}
				>
					<SelectValue />
				</SelectTrigger>
				<SelectContent>
					<SelectItem value="left">
						<Trans context="agent position">Left</Trans>
					</SelectItem>
					<SelectItem value="right">
						<Trans context="agent position">Right</Trans>
					</SelectItem>
				</SelectContent>
			</Select>
		</div>
	);
}
