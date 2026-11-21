import { Trans, useLingui } from "@lingui/react/macro";
import {
	AlertDialog,
	AlertDialogAction,
	AlertDialogDescription,
	AlertDialogFooter,
	AlertDialogHeader,
	AlertDialogTitle,
	EnterEnabledAlertDialogContent,
} from "@organon/ui/alert-dialog";
import { Button } from "@organon/ui/button";
import { toast } from "@organon/ui/sonner";
import { Switch } from "@organon/ui/switch";
import { useState } from "react";
import { LuFileCode, LuPlus, LuRefreshCw, LuTrash2 } from "react-icons/lu";
import { electronTrpc } from "renderer/lib/electron-trpc";
import { AddServerDialog } from "renderer/routes/_authenticated/components/AddServerDialog";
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
	const { data: hosts, isFetching: isListing } =
		electronTrpc.servers.list.useQuery();
	const { data: managed } = electronTrpc.servers.managed.useQuery();
	const managedAliases = new Set((managed ?? []).map((host) => host.alias));
	const [isAddOpen, setIsAddOpen] = useState(false);
	const [removing, setRemoving] = useState<string | null>(null);
	const openConfig = electronTrpc.servers.openConfig.useMutation({
		onError: () => toast.error(t({ message: "Could not open ~/.ssh/config" })),
	});
	const remove = electronTrpc.servers.remove.useMutation({
		onSuccess: () => {
			void utils.servers.list.invalidate();
			void utils.servers.managed.invalidate();
			void utils.servers.settings.invalidate();
		},
		onError: () => toast.error(t({ message: "Could not remove the server" })),
	});
	const refresh = () => {
		void utils.servers.list.invalidate();
		void utils.servers.managed.invalidate();
	};
	const setSettings = electronTrpc.servers.setSettings.useMutation({
		onSuccess: (next) => utils.servers.settings.setData(undefined, next),
	});
	const show = (id: SettingItemId) => isItemVisible(id, visibleItems);
	const removingAlias = removing ?? "";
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
					{toggle(
						"servers-alerts",
						t({ message: "Notify me about server problems" }),
						settings.alerts,
						(alerts) => setSettings.mutate({ alerts }),
						!settings.enabled,
					)}
					<p className="-mt-1 text-xs text-muted-foreground">
						<Trans>
							Organon then reads the shown servers every 5 minutes in the
							background and notifies you when one goes offline, a container
							fails or stops, or a web server stops, and when it recovers.
						</Trans>
					</p>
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
							Hosts of ~/.ssh/config and its Include files. Servers you add here
							go to ~/.ssh/config.d/organon.
						</Trans>
					</p>
					<div className="flex flex-wrap items-center gap-2">
						<Button
							size="sm"
							className="gap-1.5"
							onClick={() => setIsAddOpen(true)}
						>
							<LuPlus className="size-3.5" />
							<Trans>Add server</Trans>
						</Button>
						<Button
							size="sm"
							variant="outline"
							className="gap-1.5"
							disabled={openConfig.isPending}
							onClick={() => openConfig.mutate()}
						>
							<LuFileCode className="size-3.5" />
							<Trans>Open SSH config</Trans>
						</Button>
						<Button
							size="sm"
							variant="ghost"
							className="gap-1.5"
							disabled={isListing}
							onClick={refresh}
						>
							<LuRefreshCw
								className={isListing ? "size-3.5 animate-spin" : "size-3.5"}
							/>
							<Trans>Refresh</Trans>
						</Button>
					</div>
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
										<span className="flex min-w-0 items-center gap-2">
											<span className="truncate font-mono text-xs">
												{alias}
											</span>
											{managedAliases.has(alias) && (
												<span className="shrink-0 rounded bg-muted px-1.5 py-px text-[10px] text-muted-foreground">
													<Trans>Added in Organon</Trans>
												</span>
											)}
										</span>
										<span className="flex shrink-0 items-center gap-2">
											{managedAliases.has(alias) && (
												<Button
													size="icon"
													variant="ghost"
													className="size-7 text-muted-foreground"
													aria-label={t({ message: `Remove ${alias}` })}
													onClick={() => setRemoving(alias)}
												>
													<LuTrash2 className="size-3.5" />
												</Button>
											)}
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
										</span>
									</div>
								);
							})}
						</div>
					)}
				</div>
			)}
			<AddServerDialog open={isAddOpen} onOpenChange={setIsAddOpen} />
			<AlertDialog
				open={removing !== null}
				onOpenChange={(next) => !next && setRemoving(null)}
			>
				<EnterEnabledAlertDialogContent className="max-w-[360px]">
					<AlertDialogHeader>
						<AlertDialogTitle>
							<Trans>Remove {removingAlias}?</Trans>
						</AlertDialogTitle>
						<AlertDialogDescription>
							<Trans>
								Organon deletes its Host block from ~/.ssh/config.d/organon.
								Nothing changes on the server, and its key stays installed.
							</Trans>
						</AlertDialogDescription>
					</AlertDialogHeader>
					<AlertDialogFooter>
						<Button variant="ghost" onClick={() => setRemoving(null)}>
							<Trans>Cancel</Trans>
						</Button>
						<AlertDialogAction
							variant="destructive"
							onClick={() => removing && remove.mutate({ alias: removing })}
						>
							<Trans>Remove</Trans>
						</AlertDialogAction>
					</AlertDialogFooter>
				</EnterEnabledAlertDialogContent>
			</AlertDialog>
		</div>
	);
}
