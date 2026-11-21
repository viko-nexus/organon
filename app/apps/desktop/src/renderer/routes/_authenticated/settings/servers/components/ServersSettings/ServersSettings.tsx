import { Trans, useLingui } from "@lingui/react/macro";
import { Switch } from "@organon/ui/switch";
import { electronTrpc } from "renderer/lib/electron-trpc";
import { HighlightText } from "renderer/routes/_authenticated/settings/components/HighlightText";
import { useSettingsSearchQuery } from "renderer/stores/settings-state";
import {
	isItemVisible,
	SETTING_ITEM_ID,
	type SettingItemId,
} from "../../../utils/settings-search";

/** Settings › Servers: turning the feature on, and which SSH hosts it shows. */
export function ServersSettings({
	visibleItems,
}: {
	visibleItems?: SettingItemId[] | null;
}) {
	const { t } = useLingui();
	const searchQuery = useSettingsSearchQuery();
	const utils = electronTrpc.useUtils();
	const { data: settings } = electronTrpc.servers.settings.useQuery();
	const { data: hosts } = electronTrpc.servers.list.useQuery();
	const setSettings = electronTrpc.servers.setSettings.useMutation({
		onSuccess: (next) => utils.servers.settings.setData(undefined, next),
	});
	const show = (id: SettingItemId) => isItemVisible(id, visibleItems);
	if (!settings) return null;

	const toggle = (
		id: string,
		label: string,
		checked: boolean,
		onChange: (value: boolean) => void,
		disabled = false,
	) => (
		<div className="flex items-center justify-between gap-4">
			<label htmlFor={id} className="text-sm">
				<HighlightText text={label} query={searchQuery} />
			</label>
			<Switch
				id={id}
				checked={checked}
				disabled={disabled}
				onCheckedChange={onChange}
			/>
		</div>
	);

	return (
		<div className="p-6 max-w-4xl w-full">
			<div className="mb-8">
				<h2 className="text-xl font-semibold">
					<Trans>Servers</Trans>
				</h2>
				<p className="text-sm text-muted-foreground mt-1">
					<Trans>
						Health of your VPSes, read over your own SSH while the Servers page
						is open. Nothing is installed on the servers, and Organon keeps no
						keys or passwords: it uses your SSH config and agent.
					</Trans>
				</p>
			</div>

			{show(SETTING_ITEM_ID.SERVERS_ENABLE) && (
				<div className="mb-8 flex flex-col gap-3">
					{toggle(
						"servers-enabled",
						t({ message: "Turn on Servers" }),
						settings.enabled,
						(enabled) => setSettings.mutate({ enabled }),
					)}
					{toggle(
						"servers-sidebar",
						t({ message: "Show Servers in the sidebar" }),
						settings.showInSidebar,
						(showInSidebar) => setSettings.mutate({ showInSidebar }),
						!settings.enabled,
					)}
				</div>
			)}

			{show(SETTING_ITEM_ID.SERVERS_LIST) && (
				<div className="flex flex-col gap-2">
					<h3 className="text-sm font-medium">
						<HighlightText
							text={t({ message: "Servers from your SSH config" })}
							query={searchQuery}
						/>
					</h3>
					<p className="text-xs text-muted-foreground">
						<Trans>
							Hosts of ~/.ssh/config. Add a server there, with its key, and it
							appears here.
						</Trans>
					</p>
					{(hosts ?? []).length === 0 ? (
						<div className="rounded-lg border border-dashed px-3 py-2 text-xs text-muted-foreground">
							<Trans>No hosts in ~/.ssh/config.</Trans>
						</div>
					) : (
						<div className="flex flex-col divide-y rounded-lg border">
							{(hosts ?? []).map((alias) => {
								const shown = !settings.hidden.includes(alias);
								return (
									<div
										key={alias}
										className="flex items-center justify-between px-3 py-2"
									>
										<span className="font-mono text-xs">{alias}</span>
										<Switch
											aria-label={t({ message: `Show ${alias}` })}
											checked={shown}
											onCheckedChange={(next) =>
												setSettings.mutate({
													hidden: next
														? settings.hidden.filter((item) => item !== alias)
														: [...settings.hidden, alias],
												})
											}
										/>
									</div>
								);
							})}
						</div>
					)}
				</div>
			)}
		</div>
	);
}
