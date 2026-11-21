import { useSortable } from "@dnd-kit/sortable";
import { CSS } from "@dnd-kit/utilities";
import { Trans, useLingui } from "@lingui/react/macro";
import {
	AlertDialog,
	AlertDialogAction,
	AlertDialogCancel,
	AlertDialogContent,
	AlertDialogDescription,
	AlertDialogFooter,
	AlertDialogHeader,
	AlertDialogTitle,
	AlertDialogTrigger,
} from "@organon/ui/alert-dialog";
import { Button } from "@organon/ui/button";
import { Input } from "@organon/ui/input";
import {
	Select,
	SelectContent,
	SelectItem,
	SelectTrigger,
	SelectValue,
} from "@organon/ui/select";
import { Switch } from "@organon/ui/switch";
import { cn } from "@organon/ui/utils";
import { useEffect, useState } from "react";
import { LuGripVertical } from "react-icons/lu";
import { MessagesAccountIcon } from "renderer/components/MessagesAccountIcon";
import { useMessagesSettings } from "renderer/hooks/useMessagesSettings";
import { electronTrpc } from "renderer/lib/electron-trpc";
import {
	messagesServiceActions,
	messagesWebviews,
} from "renderer/lib/messages";
import { formatDiskSize } from "renderer/lib/messages/formatDiskSize";
import { electronTrpcClient } from "renderer/lib/trpc-client";
import { useMessagesRuntimeStore } from "renderer/stores/messages-runtime";
import { messagesPartition } from "shared/messages/catalog";
import {
	type MessagesMode,
	type MessagesServiceSettings,
	serviceDisplayName,
	serviceKey,
} from "shared/messages/settings";
import { MessagesToggleRow } from "./components/MessagesToggleRow";

const MEMORY_REFRESH_MS = 5_000;

export function MessagesServiceCard({
	service,
	sleepAfterMinutes,
	wakeEveryMinutes,
	storage,
	onCleaned,
}: {
	service: MessagesServiceSettings;
	sleepAfterMinutes: number;
	wakeEveryMinutes: number;
	storage: { totalBytes: number; cacheBytes: number } | undefined;
	onCleaned: () => void;
}) {
	const { t } = useLingui();
	const { updateService, removeAccount } = useMessagesSettings();
	const key = serviceKey(service);
	const defaultName = serviceDisplayName({ ...service, name: null });
	const isExtraAccount = service.account > 1;
	const avatar = useMessagesRuntimeStore(
		(state) => state.instances[key]?.avatar ?? null,
	);
	const [isCleaning, setIsCleaning] = useState(false);
	const totalSize = formatDiskSize(storage?.totalBytes ?? 0);
	const cacheSize = formatDiskSize(storage?.cacheBytes ?? 0);
	const cleanCache = async () => {
		setIsCleaning(true);
		try {
			await messagesServiceActions.cleanCache(key);
		} finally {
			setIsCleaning(false);
			onCleaned();
		}
	};
	const status = useMessagesRuntimeStore(
		(state) => state.instances[key]?.status ?? "sleeping",
	);
	const webContentsId = useMessagesRuntimeStore(
		(state) => state.instances[key]?.webContentsId ?? null,
	);
	const { data: memory } = electronTrpc.messages.memory.useQuery(
		{ webContentsIds: webContentsId === null ? [] : [webContentsId] },
		{
			enabled: webContentsId !== null && status !== "sleeping",
			refetchInterval: MEMORY_REFRESH_MS,
		},
	);
	const memoryMb =
		webContentsId !== null && status !== "sleeping"
			? (memory?.[webContentsId] ?? null)
			: null;
	const [nameDraft, setNameDraft] = useState(service.name ?? "");
	useEffect(() => setNameDraft(service.name ?? ""), [service.name]);
	const {
		setNodeRef,
		setActivatorNodeRef,
		attributes,
		listeners,
		isDragging,
		transform,
		transition,
	} = useSortable({ id: key });

	const commitName = () => {
		const name = nameDraft.trim();
		if (name === (service.name ?? "")) return;
		updateService(key, { name: name.length > 0 ? name : null });
	};

	const signOut = async () => {
		messagesWebviews.unload(key);
		useMessagesRuntimeStore.getState().forget(key);
		if (isExtraAccount) removeAccount(key);
		else updateService(key, { enabled: false });
		await electronTrpcClient.messages.clearData.mutate({
			partition: messagesPartition(service.id, service.account),
		});
	};

	const modeDescription: Record<MessagesMode, string> = {
		saver: t({
			message: `Sleeps after ${sleepAfterMinutes} min unused and wakes every ${wakeEveryMinutes} min. Uses the least memory.`,
		}),
		always: t({
			message:
				"Stays loaded, so messages arrive at once. Uses the most memory.",
		}),
		manual: t({
			message: "Loads when you open it and stays until you put it to sleep.",
		}),
	};

	const statusText =
		status === "sleeping"
			? t({ message: "Sleeping" })
			: status === "failed"
				? t({ message: "Could not load" })
				: status === "loading"
					? t({ message: "Loading" })
					: memoryMb !== null
						? t({ message: `Active, ${memoryMb} MB` })
						: t({ message: "Active" });

	const signOutRow = (
		<div className="flex justify-end">
			<AlertDialog>
				<AlertDialogTrigger asChild>
					<Button variant="outline" size="sm">
						{isExtraAccount ? (
							<Trans>Remove account</Trans>
						) : (
							<Trans>Log out and delete data</Trans>
						)}
					</Button>
				</AlertDialogTrigger>
				<AlertDialogContent>
					<AlertDialogHeader>
						<AlertDialogTitle>
							{isExtraAccount ? (
								<Trans>Remove {defaultName}?</Trans>
							) : (
								<Trans>Log out of {defaultName}?</Trans>
							)}
						</AlertDialogTitle>
						<AlertDialogDescription>
							{isExtraAccount ? (
								<Trans>
									This logs out of this account, deletes its sign-in, cookies
									and cached data from Organon, and removes it from Messages.
									Your chats stay on your phone and your account.
								</Trans>
							) : (
								<Trans>
									This deletes the sign-in, cookies and cached data of this
									service from Organon and turns it off. Your chats stay on your
									phone and your account.
								</Trans>
							)}
						</AlertDialogDescription>
					</AlertDialogHeader>
					<AlertDialogFooter>
						<AlertDialogCancel>
							<Trans>Cancel</Trans>
						</AlertDialogCancel>
						<AlertDialogAction onClick={() => void signOut()}>
							{isExtraAccount ? (
								<Trans>Remove account</Trans>
							) : (
								<Trans>Log out and delete data</Trans>
							)}
						</AlertDialogAction>
					</AlertDialogFooter>
				</AlertDialogContent>
			</AlertDialog>
		</div>
	);

	return (
		<div
			ref={setNodeRef}
			style={{
				transform: CSS.Translate.toString(transform),
				transition,
				opacity: isDragging ? 0.5 : undefined,
			}}
			className={cn(
				"rounded-lg border border-border bg-background",
				isDragging && "relative z-10",
			)}
		>
			<div className="flex items-center gap-3 px-3 py-2.5">
				<button
					type="button"
					ref={setActivatorNodeRef}
					aria-label={t({ message: `Move ${defaultName}` })}
					className="cursor-grab text-muted-foreground"
					{...attributes}
					{...listeners}
				>
					<LuGripVertical className="size-4" />
				</button>
				<MessagesAccountIcon
					service={service.id}
					avatar={avatar}
					className="size-6 shrink-0"
				/>
				<Input
					aria-label={t({ message: `Name for ${defaultName}` })}
					className="h-8 w-[200px]"
					placeholder={defaultName}
					value={nameDraft}
					maxLength={60}
					onChange={(event) => setNameDraft(event.target.value)}
					onBlur={commitName}
					onKeyDown={(event) => {
						if (event.key === "Enter") event.currentTarget.blur();
					}}
				/>
				<span className="flex-1 truncate text-xs text-muted-foreground">
					{service.enabled ? statusText : t({ message: "Off" })}
				</span>
				<Switch
					aria-label={t({ message: `Use ${defaultName}` })}
					checked={service.enabled}
					onCheckedChange={(enabled) => updateService(key, { enabled })}
				/>
			</div>
			{!service.enabled && isExtraAccount && (
				<div className="border-t border-border px-3 py-3 pl-10">
					{signOutRow}
				</div>
			)}
			{service.enabled && (
				<div className="space-y-3 border-t border-border px-3 py-3 pl-10">
					<div className="flex items-center justify-between gap-4">
						<div className="space-y-0.5">
							<span className="text-sm">
								<Trans>Mode</Trans>
							</span>
							<p className="text-xs text-muted-foreground">
								{modeDescription[service.mode]}
							</p>
						</div>
						<Select
							value={service.mode}
							onValueChange={(mode) =>
								updateService(key, { mode: mode as MessagesMode })
							}
						>
							<SelectTrigger className="w-[150px]">
								<SelectValue />
							</SelectTrigger>
							<SelectContent>
								<SelectItem value="saver">
									<Trans>Saver</Trans>
								</SelectItem>
								<SelectItem value="always">
									<Trans>Always on</Trans>
								</SelectItem>
								<SelectItem value="manual">
									<Trans>Manual</Trans>
								</SelectItem>
							</SelectContent>
						</Select>
					</div>
					<MessagesToggleRow
						label={t({ message: "Notifications" })}
						checked={service.notifications}
						onChange={(notifications) => updateService(key, { notifications })}
					/>
					<MessagesToggleRow
						label={t({ message: "Notification sound" })}
						checked={service.sound}
						disabled={!service.notifications}
						onChange={(sound) => updateService(key, { sound })}
					/>
					<MessagesToggleRow
						label={t({ message: "Show sender and message text" })}
						checked={service.showPreview}
						disabled={!service.notifications}
						onChange={(showPreview) => updateService(key, { showPreview })}
					/>
					<div className="flex items-center justify-between gap-4">
						<div className="space-y-0.5">
							<span className="text-sm">
								<Trans>Storage</Trans>
							</span>
							<p className="text-xs text-muted-foreground">
								{storage
									? t({
											message: `${totalSize} on disk, ${cacheSize} of it cache`,
										})
									: "…"}
							</p>
						</div>
						<Button
							variant="outline"
							size="sm"
							disabled={isCleaning || !storage || storage.cacheBytes === 0}
							onClick={() => void cleanCache()}
						>
							{isCleaning ? (
								<Trans>Cleaning…</Trans>
							) : (
								<Trans>Clean cache</Trans>
							)}
						</Button>
					</div>
					{signOutRow}
				</div>
			)}
		</div>
	);
}
