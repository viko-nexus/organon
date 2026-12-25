import { useLingui } from "@lingui/react/macro";
import { History, Plus } from "lucide-react";
import { useChatLook } from "renderer/stores/chat-look";
import { StopHeaderEvents } from "../../../StopHeaderEvents";

const BUTTON =
	"flex size-5 shrink-0 items-center justify-center rounded text-muted-foreground transition-colors hover:bg-muted hover:text-foreground";

/** The VS Code header look's own actions next to the chat title; nothing while the look is off. */
export function ChatHeaderActions({
	onNewChat,
	onOpenHistory,
}: {
	onNewChat?: () => void;
	onOpenHistory: () => void;
}) {
	const { t } = useLingui();
	const on = useChatLook("header");
	if (!on) return null;

	return (
		// The pane header pins the pane on click and closes it on middle-click.
		<StopHeaderEvents>
			<div className="flex shrink-0 items-center gap-0.5">
				{onNewChat && (
					<button
						type="button"
						aria-label={t({ message: "New chat" })}
						title={t({ message: "New chat" })}
						className={BUTTON}
						onClick={onNewChat}
					>
						<Plus className="size-3.5" />
					</button>
				)}
				<button
					type="button"
					aria-label={t({ message: "Search all chats…" })}
					title={t({ message: "Search all chats…" })}
					className={BUTTON}
					onClick={onOpenHistory}
				>
					<History className="size-3.5" />
				</button>
			</div>
		</StopHeaderEvents>
	);
}
