import { Trans, useLingui } from "@lingui/react/macro";
import {
	ContextMenu,
	ContextMenuContent,
	ContextMenuItem,
	ContextMenuSeparator,
	ContextMenuTrigger,
} from "@organon/ui/context-menu";
import { Tooltip, TooltipContent, TooltipTrigger } from "@organon/ui/tooltip";
import { cn } from "@organon/ui/utils";
import { useNavigate } from "@tanstack/react-router";
import { LuMoon } from "react-icons/lu";
import { MessagesAccountIcon } from "renderer/components/MessagesAccountIcon";
import { useMessagesSettings } from "renderer/hooks/useMessagesSettings";
import { messagesServiceActions } from "renderer/lib/messages";
import { useMessagesRuntimeStore } from "renderer/stores/messages-runtime";
import {
	type MessagesBadgeScope,
	type MessagesServiceSettings,
	serviceDisplayName,
	serviceKey,
} from "shared/messages/settings";
import { serviceBadge } from "shared/messages/unread";

export function MessagesStripButton({
	service,
	isSelected,
	badgeScope,
	onSelect,
}: {
	service: MessagesServiceSettings;
	isSelected: boolean;
	badgeScope: MessagesBadgeScope;
	onSelect: () => void;
}) {
	const { t } = useLingui();
	const navigate = useNavigate();
	const { settings, updateService } = useMessagesSettings();
	const key = serviceKey(service);
	const name = serviceDisplayName(service);
	const runtime = useMessagesRuntimeStore((state) => state.instances[key]);
	const status = runtime?.status ?? "sleeping";
	const { count: unread, dot } = serviceBadge(
		runtime?.badge,
		badgeScope,
		service,
	);
	const isAsleep = status === "sleeping";

	const statusText =
		status === "sleeping"
			? t({ message: "Sleeping" })
			: status === "failed"
				? t({ message: "Could not load" })
				: runtime?.signedIn === false
					? t({ message: "Not signed in" })
					: null;
	const label =
		unread > 0
			? t({ message: `${name}, ${unread} unread` })
			: dot
				? t({ message: `${name}, new group messages` })
				: name;

	return (
		<ContextMenu>
			<Tooltip delayDuration={300}>
				<ContextMenuTrigger asChild>
					<TooltipTrigger asChild>
						<button
							type="button"
							aria-label={label}
							aria-current={isSelected ? "page" : undefined}
							onClick={onSelect}
							className={cn(
								"relative flex size-9 items-center justify-center rounded-lg transition-colors",
								isSelected ? "bg-fill-selected" : "hover:bg-fill-hover",
							)}
						>
							<MessagesAccountIcon
								service={service.id}
								avatar={runtime?.avatar ?? null}
								className={cn("size-6", isAsleep && "opacity-40 grayscale")}
							/>
							{unread > 0 && (
								<span className="absolute -top-1 -right-1 flex h-4 min-w-4 items-center justify-center rounded-full bg-red-500 px-1 text-[10px] font-semibold tabular-nums text-white">
									{unread > 99 ? "99+" : unread}
								</span>
							)}
							{unread === 0 && dot && (
								<span className="absolute top-0.5 right-0.5 size-2 rounded-full bg-red-500" />
							)}
							{service.account > 1 && !runtime?.avatar && (
								<span className="absolute bottom-0 left-0 flex h-3.5 min-w-3.5 items-center justify-center rounded-full bg-muted px-0.5 text-[9px] font-semibold tabular-nums text-muted-foreground">
									{service.account}
								</span>
							)}
							{isAsleep && (
								<LuMoon className="absolute right-0.5 bottom-0.5 size-2.5 text-muted-foreground" />
							)}
							{status === "failed" && (
								<span className="absolute right-0.5 bottom-0.5 size-1.5 rounded-full bg-red-500" />
							)}
							{status === "ready" && runtime?.signedIn === false && (
								<span className="absolute right-0.5 bottom-0.5 size-1.5 rounded-full bg-amber-500" />
							)}
						</button>
					</TooltipTrigger>
				</ContextMenuTrigger>
				<TooltipContent side="right">
					<div className="flex flex-col">
						<span>{label}</span>
						{statusText && (
							<span className="text-muted-foreground">{statusText}</span>
						)}
					</div>
				</TooltipContent>
			</Tooltip>
			<ContextMenuContent>
				<ContextMenuItem onSelect={() => messagesServiceActions.reload(key)}>
					<Trans>Reload</Trans>
				</ContextMenuItem>
				{isAsleep ? (
					<ContextMenuItem
						onSelect={() =>
							messagesServiceActions.wake(key, settings.autoCleanCacheMb)
						}
					>
						<Trans>Wake up</Trans>
					</ContextMenuItem>
				) : (
					!isSelected &&
					service.mode !== "always" && (
						<ContextMenuItem onSelect={() => messagesServiceActions.sleep(key)}>
							<Trans>Sleep now</Trans>
						</ContextMenuItem>
					)
				)}
				<ContextMenuSeparator />
				<ContextMenuItem
					onSelect={() => updateService(key, { enabled: false })}
				>
					<Trans>Remove from Messages</Trans>
				</ContextMenuItem>
				<ContextMenuItem
					onSelect={() => void navigate({ to: "/settings/messages" })}
				>
					<Trans>Settings</Trans>
				</ContextMenuItem>
			</ContextMenuContent>
		</ContextMenu>
	);
}
