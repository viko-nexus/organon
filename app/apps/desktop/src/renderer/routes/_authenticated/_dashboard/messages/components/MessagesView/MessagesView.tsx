import { Trans, useLingui } from "@lingui/react/macro";
import { Tooltip, TooltipContent, TooltipTrigger } from "@organon/ui/tooltip";
import { useNavigate } from "@tanstack/react-router";
import { useEffect } from "react";
import { LuRotateCw } from "react-icons/lu";
import { MessagesAccountIcon } from "renderer/components/MessagesAccountIcon";
import { useMessagesSettings } from "renderer/hooks/useMessagesSettings";
import { messagesServiceActions } from "renderer/lib/messages";
import { PageHeader } from "renderer/routes/_authenticated/_dashboard/components/PageHeader";
import { LaptopPanel } from "renderer/routes/_authenticated/components/LaptopPanel";
import { LaptopPanelToggle } from "renderer/routes/_authenticated/components/LaptopPanelToggle";
import { LinkBrowserPanel } from "renderer/routes/_authenticated/components/LinkBrowserPanel";
import { LinkTabsBar } from "renderer/routes/_authenticated/components/LinkTabsBar";
import { LinkTabsView } from "renderer/routes/_authenticated/components/LinkTabsView";
import { useLinkBrowserStore } from "renderer/stores/link-browser";
import { useMessagesRuntimeStore } from "renderer/stores/messages-runtime";
import type {
	MessagesInstanceKey,
	MessagesServiceId,
} from "shared/messages/catalog";
import { serviceDisplayName, serviceKey } from "shared/messages/settings";
import { selectMessagesService } from "../../utils/selectMessagesService";
import { showMessagesService } from "../../utils/showMessagesService";
import { MessagesEmptyState } from "../MessagesEmptyState";
import { MessagesServiceFrame } from "../MessagesServiceFrame";
import { MessagesServiceStrip } from "../MessagesServiceStrip";

let lastSelectedKey: MessagesInstanceKey | null = null;

export function MessagesView({
	requestedKey,
}: {
	requestedKey: MessagesInstanceKey | null;
}) {
	const { t } = useLingui();
	const navigate = useNavigate();
	const { settings, isLoaded, addAccount } = useMessagesSettings();
	const isOwner = useMessagesRuntimeStore((state) => state.isOwner);
	const instances = useMessagesRuntimeStore((state) => state.instances);
	const linkTabShown = useLinkBrowserStore(
		(state) => state.tabs.messages.active !== null,
	);
	const selectedKey = selectMessagesService(
		settings.services,
		requestedKey,
		lastSelectedKey,
	);
	const selected =
		settings.services.find((service) => serviceKey(service) === selectedKey) ??
		null;

	useEffect(() => {
		if (selectedKey) lastSelectedKey = selectedKey;
	}, [selectedKey]);

	const select = (key: MessagesInstanceKey) =>
		showMessagesService(
			key,
			(service) => void navigate({ to: "/messages", search: { service } }),
		);
	const add = (id: MessagesServiceId) => {
		const key = addAccount(id);
		if (key) select(key);
	};

	return (
		<div className="flex h-full min-h-0 min-w-0 flex-1 flex-col bg-background">
			<PageHeader
				start={
					<LinkTabsBar
						source="messages"
						home={
							<div className="flex min-w-0 items-center gap-2 text-sm font-medium">
								{selected && isOwner ? (
									<>
										<MessagesAccountIcon
											service={selected.id}
											avatar={instances[serviceKey(selected)]?.avatar ?? null}
											className="size-5"
										/>
										<span className="truncate">
											{serviceDisplayName(selected)}
										</span>
									</>
								) : (
									<Trans>Messages</Trans>
								)}
							</div>
						}
					/>
				}
				end={
					<div className="flex items-center gap-1">
						{selected && isOwner && (
							<Tooltip delayDuration={300}>
								<TooltipTrigger asChild>
									<button
										type="button"
										aria-label={t({ message: "Reload" })}
										onClick={() =>
											messagesServiceActions.reload(serviceKey(selected))
										}
										className="flex size-7 items-center justify-center rounded-md text-muted-foreground transition-colors hover:bg-fill-hover"
									>
										<LuRotateCw className="size-3.5" strokeWidth={1.5} />
									</button>
								</TooltipTrigger>
								<TooltipContent>
									<Trans>Reload</Trans>
								</TooltipContent>
							</Tooltip>
						)}
						<LaptopPanelToggle />
					</div>
				}
			/>
			<div className="flex min-h-0 flex-1">
				<div className="flex min-h-0 min-w-0 flex-1 flex-col">
					{!isLoaded ? null : !isOwner ? (
						<div className="flex flex-1 items-center justify-center p-8 text-sm text-muted-foreground">
							<Trans>Messages is open in another Organon window.</Trans>
						</div>
					) : !selected || !selectedKey ? (
						<MessagesEmptyState onAdd={add} />
					) : (
						<div className="flex min-h-0 flex-1 border-t border-border">
							<MessagesServiceStrip
								services={settings.services}
								selectedKey={selectedKey}
								badgeScope={settings.badgeScope}
								onSelect={select}
								onAdd={add}
							/>
							<div className="relative flex min-h-0 min-w-0 flex-1">
								<MessagesServiceFrame
									key={selectedKey}
									service={selected}
									covered={linkTabShown}
								/>
								<LinkTabsView source="messages" />
							</div>
							<LinkBrowserPanel />
						</div>
					)}
				</div>
				<LaptopPanel />
			</div>
		</div>
	);
}
