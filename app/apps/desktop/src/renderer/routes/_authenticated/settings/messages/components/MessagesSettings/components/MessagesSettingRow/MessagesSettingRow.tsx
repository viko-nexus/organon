import { Label } from "@organon/ui/label";
import type { ReactNode } from "react";
import { HighlightText } from "renderer/routes/_authenticated/settings/components/HighlightText";
import { useSettingsSearchQuery } from "renderer/stores/settings-state";

export function MessagesSettingRow({
	id,
	title,
	description,
	children,
}: {
	id: string;
	title: string;
	description: ReactNode;
	children: ReactNode;
}) {
	const searchQuery = useSettingsSearchQuery();
	return (
		<div className="flex items-center justify-between gap-4">
			<div className="space-y-0.5">
				<Label htmlFor={id} className="text-sm font-medium">
					<HighlightText text={title} query={searchQuery} />
				</Label>
				<p className="text-xs text-muted-foreground">{description}</p>
			</div>
			{children}
		</div>
	);
}
