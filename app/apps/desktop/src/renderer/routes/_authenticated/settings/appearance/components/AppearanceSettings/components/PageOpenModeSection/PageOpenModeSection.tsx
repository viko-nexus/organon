import { Trans, useLingui } from "@lingui/react/macro";
import {
	Select,
	SelectContent,
	SelectItem,
	SelectTrigger,
	SelectValue,
} from "@organon/ui/select";
import { HighlightText } from "renderer/routes/_authenticated/settings/components/HighlightText";
import {
	type LayerMode,
	type LayerPage,
	usePageLayerStore,
} from "renderer/stores/page-layer";
import { useSettingsSearchQuery } from "renderer/stores/settings-state";

/** One "Open as" choice per sidebar page (phase 22, D-115). */
export function PageOpenModeSection({ pages }: { pages: LayerPage[] }) {
	const { t } = useLingui();
	const searchQuery = useSettingsSearchQuery();
	const openModes = usePageLayerStore((state) => state.openModes);
	const setOpenMode = usePageLayerStore((state) => state.setOpenMode);
	const titles: Record<LayerPage, string> = {
		pullRequests: t({ message: "Pull requests" }),
		messages: t({ message: "Messages" }),
		workspaces: t({ message: "Workspaces" }),
		mail: t({ message: "Mail" }),
		servers: t({ message: "Servers" }),
		usage: t({ message: "Usage" }),
	};

	return (
		<div className="p-4">
			<div className="text-sm font-medium">
				<HighlightText
					text={t({ message: "Sidebar pages" })}
					query={searchQuery}
				/>
			</div>
			<div className="text-xs text-muted-foreground">
				<HighlightText
					text={t({
						message:
							"Open each page as a layer beside the chat pane, or as a full page that covers it.",
					})}
					query={searchQuery}
				/>
			</div>
			<div className="mt-3 flex flex-col gap-2">
				{pages.map((page) => (
					<div key={page} className="flex items-center justify-between gap-6">
						<span className="text-sm">
							<HighlightText text={titles[page]} query={searchQuery} />
						</span>
						<Select
							value={openModes[page] ?? "layer"}
							onValueChange={(mode) => setOpenMode(page, mode as LayerMode)}
						>
							<SelectTrigger
								size="sm"
								className="w-auto min-w-44 px-2"
								aria-label={titles[page]}
							>
								<SelectValue />
							</SelectTrigger>
							<SelectContent>
								<SelectItem value="layer">
									<Trans>Layer</Trans>
								</SelectItem>
								<SelectItem value="fullPage">
									<Trans>Full page</Trans>
								</SelectItem>
							</SelectContent>
						</Select>
					</div>
				))}
			</div>
		</div>
	);
}
