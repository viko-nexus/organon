import { Trans, useLingui } from "@lingui/react/macro";
import { Button } from "@organon/ui/button";
import { LuMessagesSquare } from "react-icons/lu";
import { MessagesServiceIcon } from "renderer/components/MessagesServiceIcon";
import {
	MESSAGES_SERVICE_IDS,
	MESSAGES_SERVICES,
	type MessagesServiceId,
} from "shared/messages/catalog";

export function MessagesEmptyState({
	onAdd,
}: {
	onAdd: (id: MessagesServiceId) => void;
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
					{MESSAGES_SERVICE_IDS.map((id) => {
						const name = MESSAGES_SERVICES[id].name;
						return (
							<Button
								key={id}
								variant="outline"
								className="justify-start gap-2"
								onClick={() => onAdd(id)}
							>
								<MessagesServiceIcon service={id} className="size-4" />
								{t({ message: `Add ${name}` })}
							</Button>
						);
					})}
				</div>
			</div>
		</div>
	);
}
