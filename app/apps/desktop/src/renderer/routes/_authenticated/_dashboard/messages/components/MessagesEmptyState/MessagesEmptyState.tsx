import { Trans, useLingui } from "@lingui/react/macro";
import { Button } from "@organon/ui/button";
import { LuMessagesSquare } from "react-icons/lu";
import { MessagesServiceIcon } from "renderer/components/MessagesServiceIcon";
import type { MessagesInstanceKey } from "shared/messages/catalog";
import {
	type MessagesServiceSettings,
	serviceDisplayName,
	serviceKey,
} from "shared/messages/settings";

export function MessagesEmptyState({
	services,
	onEnable,
}: {
	services: MessagesServiceSettings[];
	onEnable: (key: MessagesInstanceKey) => void;
}) {
	const { t } = useLingui();
	return (
		<div className="flex flex-1 items-center justify-center p-8">
			<div className="flex max-w-md flex-col items-center gap-3 text-center">
				<LuMessagesSquare
					className="size-8 text-muted-foreground"
					strokeWidth={1.5}
				/>
				<h2 className="text-base font-medium">
					<Trans>Your chats, next to your work</Trans>
				</h2>
				<p className="text-sm text-muted-foreground text-wrap-pretty">
					<Trans>
						Add WhatsApp, Telegram or Google Chat. Each opens its web version,
						and you sign in once, as in a browser.
					</Trans>
				</p>
				<div className="mt-2 flex w-full max-w-60 flex-col gap-2">
					{services.map((service) => {
						const name = serviceDisplayName(service);
						return (
							<Button
								key={serviceKey(service)}
								variant="outline"
								className="justify-start gap-2"
								onClick={() => onEnable(serviceKey(service))}
							>
								<MessagesServiceIcon service={service.id} className="size-4" />
								{t({ message: `Add ${name}` })}
							</Button>
						);
					})}
				</div>
			</div>
		</div>
	);
}
