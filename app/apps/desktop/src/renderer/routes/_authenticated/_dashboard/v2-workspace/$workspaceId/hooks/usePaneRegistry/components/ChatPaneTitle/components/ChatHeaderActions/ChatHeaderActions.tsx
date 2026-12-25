import { useLingui } from "@lingui/react/macro";
import { History, Plus } from "lucide-react";
import type { MouseEvent } from "react";
import { useChatLook } from "renderer/stores/chat-look";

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

	const run = (action: () => void) => (event: MouseEvent) => {
		// The pane header pins the pane on click.
		event.stopPropagation();
		action();
	};

	return (
		<div className="flex shrink-0 items-center gap-0.5">
			{onNewChat && (
				<button
					type="button"
					aria-label={t({ message: "New chat" })}
					title={t({ message: "New chat" })}
					className={BUTTON}
					onClick={run(onNewChat)}
				>
					<Plus className="size-3.5" />
				</button>
			)}
			<button
				type="button"
				aria-label={t({ message: "Search all chats…" })}
				title={t({ message: "Search all chats…" })}
				className={BUTTON}
				onClick={run(onOpenHistory)}
			>
				<History className="size-3.5" />
			</button>
		</div>
	);
}
