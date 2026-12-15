import type { ReactNode } from "react";

export const SETTINGS_LINK_ROW_CLASS =
	"flex items-center gap-3 px-3 py-2.5 text-sm hover:bg-fill-hover";

export function SettingsLinkRow({
	title,
	detail,
}: {
	title: string;
	detail: ReactNode;
}) {
	return (
		<span className="min-w-0 flex-1">
			<span className="block font-medium">{title}</span>
			<span className="block truncate text-xs text-muted-foreground">
				{detail}
			</span>
		</span>
	);
}
