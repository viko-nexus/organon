import { Trans, useLingui } from "@lingui/react/macro";
import { useFormat } from "@organon/i18n/react";
import { Button } from "@organon/ui/button";
import { Input } from "@organon/ui/input";
import { Label } from "@organon/ui/label";
import {
	Select,
	SelectContent,
	SelectItem,
	SelectTrigger,
	SelectValue,
} from "@organon/ui/select";
import { useEffect, useState } from "react";
import { TbDownload } from "react-icons/tb";
import { ImportHistoryDialog } from "renderer/components/ImportHistoryDialog";
import { electronTrpc } from "renderer/lib/electron-trpc";
import { HighlightText } from "renderer/routes/_authenticated/settings/components/HighlightText";
import { useSettingsSearchQuery } from "renderer/stores/settings-state";
import {
	isItemVisible,
	SETTING_ITEM_ID,
	type SettingItemId,
} from "../../../utils/settings-search";

import { BrowserLinkSettings } from "./components/BrowserLinkSettings";

const ZOOM_OPTIONS = [0.5, 0.67, 0.75, 0.8, 0.9, 1, 1.1, 1.25, 1.5, 1.75, 2];

interface BrowserSettingsProps {
	visibleItems?: SettingItemId[] | null;
}

export function BrowserSettings({ visibleItems }: BrowserSettingsProps) {
	const { t } = useLingui();
	const searchQuery = useSettingsSearchQuery();
	const [isImportOpen, setIsImportOpen] = useState(false);

	const showHomepage = isItemVisible(
		SETTING_ITEM_ID.BROWSER_HOMEPAGE,
		visibleItems,
	);
	const showDefaultZoom = isItemVisible(
		SETTING_ITEM_ID.BROWSER_DEFAULT_ZOOM,
		visibleItems,
	);
	const showImportHistory = isItemVisible(
		SETTING_ITEM_ID.BROWSER_IMPORT_HISTORY,
		visibleItems,
	);

	const utils = electronTrpc.useUtils();
	const { formatPercent } = useFormat();
	const { data: defaultZoom } =
		electronTrpc.settings.getBrowserDefaultZoom.useQuery();
	const setDefaultZoom =
		electronTrpc.settings.setBrowserDefaultZoom.useMutation({
			onMutate: ({ zoomFactor }) => {
				utils.settings.getBrowserDefaultZoom.setData(undefined, zoomFactor);
			},
			onSettled: () => utils.settings.getBrowserDefaultZoom.invalidate(),
		});
	const { data: homepageUrl, isLoading: isHomepageLoading } =
		electronTrpc.settings.getBrowserHomepageUrl.useQuery();
	const setHomepageUrl =
		electronTrpc.settings.setBrowserHomepageUrl.useMutation({
			onSettled: () => {
				utils.settings.getBrowserHomepageUrl.invalidate();
			},
		});

	// Local draft so the field stays editable while the query/mutation settle.
	const [draft, setDraft] = useState("");
	useEffect(() => {
		setDraft(homepageUrl ?? "");
	}, [homepageUrl]);

	const commitHomepage = () => {
		const next = draft.trim();
		if (next === (homepageUrl ?? "")) return;
		setHomepageUrl.mutate({ url: next.length > 0 ? next : null });
	};

	return (
		<div className="p-6 max-w-4xl w-full">
			<div className="mb-8">
				<h2 className="text-xl font-semibold">
					<Trans>Browser</Trans>
				</h2>
				<p className="text-sm text-muted-foreground mt-1">
					<Trans>Configure the in-app browser</Trans>
				</p>
			</div>

			<div className="space-y-6">
				{showHomepage && (
					<div className="flex items-center justify-between gap-4">
						<div className="space-y-0.5">
							<Label htmlFor="browser-homepage" className="text-sm font-medium">
								<HighlightText
									text={t({
										message: "Browser homepage",
									})}
									query={searchQuery}
								/>
							</Label>
							<p className="text-xs text-muted-foreground">
								<Trans>
									The page new in-app browser tabs open to. Leave empty for a
									blank page.
								</Trans>
							</p>
						</div>
						<Input
							id="browser-homepage"
							className="w-[260px]"
							placeholder="about:blank"
							value={draft}
							disabled={isHomepageLoading}
							onChange={(event) => setDraft(event.target.value)}
							onBlur={commitHomepage}
							onKeyDown={(event) => {
								if (event.key === "Enter") event.currentTarget.blur();
							}}
						/>
					</div>
				)}

				{showDefaultZoom && (
					<div className="flex items-center justify-between gap-4">
						<div className="space-y-0.5">
							<Label
								htmlFor="browser-default-zoom"
								className="text-sm font-medium"
							>
								<HighlightText
									text={t({ message: "Default zoom" })}
									query={searchQuery}
								/>
							</Label>
							<p className="text-xs text-muted-foreground">
								<Trans>
									Pages in the in-app browser open at this zoom. A site you zoom
									by hand keeps its own zoom.
								</Trans>
							</p>
						</div>
						<Select
							value={String(defaultZoom ?? 1)}
							disabled={defaultZoom === undefined}
							onValueChange={(value) =>
								setDefaultZoom.mutate({ zoomFactor: Number(value) })
							}
						>
							<SelectTrigger
								id="browser-default-zoom"
								size="sm"
								className="w-[120px] shrink-0"
							>
								<SelectValue />
							</SelectTrigger>
							<SelectContent>
								{ZOOM_OPTIONS.map((zoom) => (
									<SelectItem key={zoom} value={String(zoom)}>
										{formatPercent(zoom, { maximumFractionDigits: 0 })}
									</SelectItem>
								))}
							</SelectContent>
						</Select>
					</div>
				)}

				{showImportHistory && (
					<div className="flex items-center justify-between gap-4">
						<div className="space-y-0.5">
							<Label className="text-sm font-medium">
								<HighlightText
									text={t({
										message: "Import settings from another browser",
									})}
									query={searchQuery}
								/>
							</Label>
							<p className="text-xs text-muted-foreground">
								<Trans>
									Copy browsing history and logins from Chrome, Brave, Arc, or
									another Chromium browser into Organon.
								</Trans>
							</p>
						</div>
						<Button
							variant="outline"
							size="sm"
							className="gap-2 shrink-0"
							onClick={() => setIsImportOpen(true)}
						>
							<TbDownload className="size-4" />
							<Trans>Import…</Trans>
						</Button>
					</div>
				)}
				{[
					SETTING_ITEM_ID.LINKS_URL,
					SETTING_ITEM_ID.LINKS_PORT,
					SETTING_ITEM_ID.LINKS_MAIL_MESSAGES,
				].some((id) => isItemVisible(id, visibleItems)) && (
					<BrowserLinkSettings visibleItems={visibleItems} />
				)}
			</div>

			<ImportHistoryDialog open={isImportOpen} onOpenChange={setIsImportOpen} />
		</div>
	);
}
