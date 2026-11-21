import {
	closestCenter,
	DndContext,
	type DragEndEvent,
	KeyboardSensor,
	MouseSensor,
	useSensor,
	useSensors,
} from "@dnd-kit/core";
import {
	SortableContext,
	verticalListSortingStrategy,
} from "@dnd-kit/sortable";
import { Trans, useLingui } from "@lingui/react/macro";
import { Button } from "@organon/ui/button";
import {
	DropdownMenu,
	DropdownMenuContent,
	DropdownMenuItem,
	DropdownMenuTrigger,
} from "@organon/ui/dropdown-menu";
import {
	Select,
	SelectContent,
	SelectItem,
	SelectTrigger,
	SelectValue,
} from "@organon/ui/select";
import { Switch } from "@organon/ui/switch";
import { LuPlus } from "react-icons/lu";
import { MessagesServiceIcon } from "renderer/components/MessagesServiceIcon";
import { useMessagesSettings } from "renderer/hooks/useMessagesSettings";
import { electronTrpc } from "renderer/lib/electron-trpc";
import { formatDiskSize } from "renderer/lib/messages/formatDiskSize";
import { HighlightText } from "renderer/routes/_authenticated/settings/components/HighlightText";
import { useSettingsSearchQuery } from "renderer/stores/settings-state";
import {
	MESSAGES_MAX_ACCOUNTS,
	MESSAGES_SERVICE_IDS,
	MESSAGES_SERVICES,
	messagesPartition,
} from "shared/messages/catalog";
import {
	type MessagesBadgeScope,
	moveMessagesService,
	nextAccountSlot,
	serviceKey,
} from "shared/messages/settings";
import {
	isItemVisible,
	SETTING_ITEM_ID,
	type SettingItemId,
} from "../../../utils/settings-search";
import { MessagesServiceCard } from "./components/MessagesServiceCard";
import { MessagesSettingRow } from "./components/MessagesSettingRow";

const SLEEP_AFTER_OPTIONS = [1, 5, 10, 15, 30, 60];
const AUTO_CLEAN_OPTIONS_MB = [300, 500, 1000, 2000];
const STORAGE_REFRESH_MS = 10_000;
const WAKE_EVERY_OPTIONS = [5, 15, 30, 60, 120];

export function MessagesSettings({
	visibleItems,
}: {
	visibleItems?: SettingItemId[] | null;
}) {
	const { t } = useLingui();
	const searchQuery = useSettingsSearchQuery();
	const { settings, update, addAccount } = useMessagesSettings();
	const maxAccounts = MESSAGES_MAX_ACCOUNTS;
	const partitions = settings.services.map((service) =>
		messagesPartition(service.id, service.account),
	);
	const { data: storage, refetch: refetchStorage } =
		electronTrpc.messages.storage.useQuery(
			{ partitions },
			{ refetchInterval: STORAGE_REFRESH_MS },
		);
	const totalSize = formatDiskSize(
		Object.values(storage ?? {}).reduce(
			(sum, item) => sum + item.totalBytes,
			0,
		),
	);
	const sensors = useSensors(
		useSensor(MouseSensor, { activationConstraint: { distance: 4 } }),
		useSensor(KeyboardSensor),
	);
	const show = (id: SettingItemId) => isItemVisible(id, visibleItems);
	const minutesLabel = (minutes: number) =>
		t({ message: `${minutes} min`, comment: "A number of minutes" });

	const handleDragEnd = ({ active, over }: DragEndEvent) => {
		if (!over || active.id === over.id) return;
		update((current) =>
			moveMessagesService(current, String(active.id), String(over.id)),
		);
	};

	return (
		<div className="p-6 max-w-4xl w-full">
			<div className="mb-8">
				<h2 className="text-xl font-semibold">
					<Trans>Messages</Trans>
				</h2>
				<p className="text-sm text-muted-foreground mt-1">
					<Trans>
						Chat apps inside Organon. Each service opens its web version in a
						session of its own.
					</Trans>
				</p>
			</div>

			<div className="space-y-6">
				{show(SETTING_ITEM_ID.MESSAGES_SIDEBAR) && (
					<MessagesSettingRow
						id="messages-sidebar"
						title={t({ message: "Show Messages in the sidebar" })}
						description={
							<Trans>Shows the Messages entry with its unread count.</Trans>
						}
					>
						<Switch
							id="messages-sidebar"
							checked={settings.showInSidebar}
							onCheckedChange={(showInSidebar) =>
								update((current) => ({ ...current, showInSidebar }))
							}
						/>
					</MessagesSettingRow>
				)}

				{show(SETTING_ITEM_ID.MESSAGES_BADGE) && (
					<MessagesSettingRow
						id="messages-badge"
						title={t({ message: "Unread count" })}
						description={
							<Trans>
								The number in the sidebar and the Dock. When only groups have
								new messages, a dot shows instead. WhatsApp counts muted chats
								as groups, with no dot.
							</Trans>
						}
					>
						<Select
							value={settings.badgeScope}
							onValueChange={(badgeScope) =>
								update((current) => ({
									...current,
									badgeScope: badgeScope as MessagesBadgeScope,
								}))
							}
						>
							<SelectTrigger id="messages-badge" className="w-[220px]">
								<SelectValue />
							</SelectTrigger>
							<SelectContent>
								<SelectItem value="direct">
									<Trans>Direct chats only</Trans>
								</SelectItem>
								<SelectItem value="all">
									<Trans>Direct chats and groups</Trans>
								</SelectItem>
							</SelectContent>
						</Select>
					</MessagesSettingRow>
				)}

				{show(SETTING_ITEM_ID.MESSAGES_SAVER) && (
					<MessagesSettingRow
						id="messages-sleep-after"
						title={t({ message: "Memory saver" })}
						description={
							<Trans>
								In saver mode, a service sleeps when unused and wakes up on a
								schedule to fetch new messages.
							</Trans>
						}
					>
						<div className="grid grid-cols-[auto_104px] items-center gap-x-2 gap-y-1.5 text-xs text-muted-foreground">
							<Trans>Sleep after</Trans>
							<Select
								value={String(settings.sleepAfterMinutes)}
								onValueChange={(value) =>
									update((current) => ({
										...current,
										sleepAfterMinutes: Number(value),
									}))
								}
							>
								<SelectTrigger id="messages-sleep-after" className="w-full">
									<SelectValue />
								</SelectTrigger>
								<SelectContent>
									{withCurrent(
										SLEEP_AFTER_OPTIONS,
										settings.sleepAfterMinutes,
									).map((minutes) => (
										<SelectItem key={minutes} value={String(minutes)}>
											{minutesLabel(minutes)}
										</SelectItem>
									))}
								</SelectContent>
							</Select>
							<Trans>Wake every</Trans>
							<Select
								value={String(settings.wakeEveryMinutes)}
								onValueChange={(value) =>
									update((current) => ({
										...current,
										wakeEveryMinutes: Number(value),
									}))
								}
							>
								<SelectTrigger className="w-full">
									<SelectValue />
								</SelectTrigger>
								<SelectContent>
									{withCurrent(
										WAKE_EVERY_OPTIONS,
										settings.wakeEveryMinutes,
									).map((minutes) => (
										<SelectItem key={minutes} value={String(minutes)}>
											{minutesLabel(minutes)}
										</SelectItem>
									))}
								</SelectContent>
							</Select>
						</div>
					</MessagesSettingRow>
				)}

				{show(SETTING_ITEM_ID.MESSAGES_STORAGE) && (
					<MessagesSettingRow
						id="messages-auto-clean"
						title={t({ message: "Clean the cache automatically" })}
						description={
							<>
								<Trans>
									When an account wakes up with more cache than this, its cache
									is cleaned first. Sign-in and chats stay.
								</Trans>{" "}
								{storage && (
									<Trans>Messages now uses {totalSize} on disk.</Trans>
								)}
							</>
						}
					>
						<Select
							value={
								settings.autoCleanCacheMb === null
									? "off"
									: String(settings.autoCleanCacheMb)
							}
							onValueChange={(value) =>
								update((current) => ({
									...current,
									autoCleanCacheMb: value === "off" ? null : Number(value),
								}))
							}
						>
							<SelectTrigger id="messages-auto-clean" className="w-[150px]">
								<SelectValue />
							</SelectTrigger>
							<SelectContent>
								<SelectItem value="off">
									<Trans>Off</Trans>
								</SelectItem>
								{withCurrent(
									AUTO_CLEAN_OPTIONS_MB,
									settings.autoCleanCacheMb ?? AUTO_CLEAN_OPTIONS_MB[1] ?? 500,
								).map((mb) => {
									const limit = formatDiskSize(mb * 1000 ** 2);
									return (
										<SelectItem key={mb} value={String(mb)}>
											{t({ message: `Over ${limit}` })}
										</SelectItem>
									);
								})}
							</SelectContent>
						</Select>
					</MessagesSettingRow>
				)}

				{show(SETTING_ITEM_ID.MESSAGES_SERVICES) && (
					<div className="space-y-3 pt-2">
						<div className="space-y-0.5">
							<h3 className="text-sm font-medium">
								<HighlightText
									text={t({ message: "Chat services" })}
									query={searchQuery}
								/>
							</h3>
							<p className="text-xs text-muted-foreground">
								<Trans>
									Drag a service to change its place in the list. Each service
									can have up to {maxAccounts} accounts.
								</Trans>
							</p>
						</div>
						<DndContext
							sensors={sensors}
							collisionDetection={closestCenter}
							onDragEnd={handleDragEnd}
						>
							<SortableContext
								items={settings.services.map(serviceKey)}
								strategy={verticalListSortingStrategy}
							>
								<div className="space-y-2">
									{settings.services.map((service) => (
										<MessagesServiceCard
											key={serviceKey(service)}
											service={service}
											sleepAfterMinutes={settings.sleepAfterMinutes}
											wakeEveryMinutes={settings.wakeEveryMinutes}
											storage={
												storage?.[
													messagesPartition(service.id, service.account)
												]
											}
											onCleaned={() => void refetchStorage()}
										/>
									))}
								</div>
							</SortableContext>
						</DndContext>
						<DropdownMenu>
							<DropdownMenuTrigger asChild>
								<Button variant="outline" size="sm" className="gap-1.5">
									<LuPlus className="size-3.5" />
									<Trans>Add account</Trans>
								</Button>
							</DropdownMenuTrigger>
							<DropdownMenuContent align="start">
								{MESSAGES_SERVICE_IDS.map((id) => {
									const slot = nextAccountSlot(settings.services, id);
									const name = MESSAGES_SERVICES[id].name;
									return (
										<DropdownMenuItem
											key={id}
											className="gap-2"
											disabled={slot === "full"}
											onSelect={() => addAccount(id)}
										>
											<MessagesServiceIcon service={id} className="size-4" />
											{slot === "first"
												? name
												: t({ message: `Another ${name} account` })}
										</DropdownMenuItem>
									);
								})}
							</DropdownMenuContent>
						</DropdownMenu>
					</div>
				)}
			</div>
		</div>
	);
}

function withCurrent(options: number[], current: number): number[] {
	return options.includes(current)
		? options
		: [...options, current].sort((a, b) => a - b);
}
