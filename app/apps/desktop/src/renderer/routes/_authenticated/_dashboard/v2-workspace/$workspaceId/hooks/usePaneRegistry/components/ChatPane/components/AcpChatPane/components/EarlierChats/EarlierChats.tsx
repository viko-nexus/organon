import { useLingui } from "@lingui/react/macro";
import { cn } from "@organon/ui/utils";
import { useState } from "react";
import { LuHistory } from "react-icons/lu";
import type { EarlierChat } from "renderer/routes/_authenticated/_dashboard/v2-workspace/$workspaceId/types";
import { EarlierChatTranscript } from "./components/EarlierChatTranscript";

const LINE_CLASS =
	"flex w-full items-center gap-1.5 px-4 py-1.5 text-left text-xs text-muted-foreground";

/**
 * Above a chat that switched provider or login: opens the earlier conversation read-only.
 * Loaded only when opened.
 */
export function EarlierChats({ chats }: { chats: readonly EarlierChat[] }) {
	const { t } = useLingui();
	const [open, setOpen] = useState(false);
	const last = chats.at(-1);
	if (!last) return null;
	const title = t({ message: `Continued from the ${last.label} chat` });
	return (
		<div className="shrink-0 border-b border-border">
			<button
				type="button"
				aria-expanded={open}
				onClick={() => setOpen((value) => !value)}
				className={cn(LINE_CLASS, "transition-colors hover:bg-fill-hover")}
			>
				<LuHistory className="size-3.5 shrink-0" />
				<span className="truncate">{title}</span>
				<span className="ml-auto shrink-0">
					{open
						? t({ message: "Hide earlier messages" })
						: t({ message: "Show earlier messages" })}
				</span>
			</button>
			{open && (
				<div className="max-h-[40vh] overflow-y-auto px-4 pb-2">
					{chats.map((chat) => (
						<EarlierChatTranscript key={chat.sessionId} chat={chat} />
					))}
				</div>
			)}
		</div>
	);
}
