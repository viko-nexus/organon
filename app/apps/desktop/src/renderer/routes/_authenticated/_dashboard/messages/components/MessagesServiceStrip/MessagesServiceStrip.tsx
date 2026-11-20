import { Trans, useLingui } from "@lingui/react/macro";
import {
	DropdownMenu,
	DropdownMenuContent,
	DropdownMenuItem,
	DropdownMenuTrigger,
} from "@organon/ui/dropdown-menu";
import { Tooltip, TooltipContent, TooltipTrigger } from "@organon/ui/tooltip";
import { useNavigate } from "@tanstack/react-router";
import { LuPlus, LuSettings } from "react-icons/lu";
import { MessagesServiceIcon } from "renderer/components/MessagesServiceIcon";
import type { MessagesInstanceKey } from "shared/messages/catalog";
import {
	type MessagesBadgeScope,
	type MessagesServiceSettings,
	serviceDisplayName,
	serviceKey,
} from "shared/messages/settings";
import { MessagesStripButton } from "./components/MessagesStripButton";

export function MessagesServiceStrip({
	services,
	selectedKey,
	badgeScope,
	onSelect,
	onEnable,
}: {
	services: MessagesServiceSettings[];
	selectedKey: MessagesInstanceKey;
	badgeScope: MessagesBadgeScope;
	onSelect: (key: MessagesInstanceKey) => void;
	onEnable: (key: MessagesInstanceKey) => void;
}) {
	const { t } = useLingui();
	const navigate = useNavigate();
	const enabled = services.filter((service) => service.enabled);
	const disabled = services.filter((service) => !service.enabled);

	return (
		<nav
			aria-label={t({ message: "Messages services" })}
			className="flex w-14 shrink-0 flex-col items-center gap-2 border-r border-border py-3"
		>
			{enabled.map((service) => (
				<MessagesStripButton
					key={serviceKey(service)}
					service={service}
					isSelected={serviceKey(service) === selectedKey}
					badgeScope={badgeScope}
					onSelect={() => onSelect(serviceKey(service))}
				/>
			))}
			{disabled.length > 0 && (
				<DropdownMenu>
					<Tooltip delayDuration={300}>
						<TooltipTrigger asChild>
							<DropdownMenuTrigger asChild>
								<button
									type="button"
									aria-label={t({ message: "Add a service" })}
									className="flex size-9 items-center justify-center rounded-lg text-muted-foreground transition-colors hover:bg-fill-hover"
								>
									<LuPlus className="size-4" />
								</button>
							</DropdownMenuTrigger>
						</TooltipTrigger>
						<TooltipContent side="right">
							<Trans>Add a service</Trans>
						</TooltipContent>
					</Tooltip>
					<DropdownMenuContent side="right" align="start">
						{disabled.map((service) => (
							<DropdownMenuItem
								key={serviceKey(service)}
								className="gap-2"
								onSelect={() => onEnable(serviceKey(service))}
							>
								<MessagesServiceIcon service={service.id} className="size-4" />
								{serviceDisplayName(service)}
							</DropdownMenuItem>
						))}
					</DropdownMenuContent>
				</DropdownMenu>
			)}
			<div className="flex-1" />
			<Tooltip delayDuration={300}>
				<TooltipTrigger asChild>
					<button
						type="button"
						aria-label={t({ message: "Messages settings" })}
						onClick={() => void navigate({ to: "/settings/messages" })}
						className="flex size-9 items-center justify-center rounded-lg text-muted-foreground transition-colors hover:bg-fill-hover"
					>
						<LuSettings className="size-4" strokeWidth={1.5} />
					</button>
				</TooltipTrigger>
				<TooltipContent side="right">
					<Trans>Messages settings</Trans>
				</TooltipContent>
			</Tooltip>
		</nav>
	);
}
