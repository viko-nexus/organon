import { useLingui } from "@lingui/react/macro";
import { useState } from "react";
import { LuHistory } from "react-icons/lu";
import type { EarlierChat } from "renderer/routes/_authenticated/_dashboard/v2-workspace/$workspaceId/types";
import { EarlierChatTranscript } from "./components/EarlierChatTranscript";

/**
 * Above a chat that switched provider: names the chat it continues, and opens
 * the earlier conversation read-only. Loaded only when opened.
 */
export function EarlierChats({ chats }: { chats: readonly EarlierChat[] }) {
	const { t } = useLingui();
	const [open, setOpen] = useState(false);
	const last = chats.at(-1);
	if (!last) return null;
	return (
		<div className="shrink-0 border-b border-border">
			<button
				type="button"
				aria-expanded={open}
				onClick={() => setOpen((value) => !value)}
				className="flex w-full items-center gap-1.5 px-4 py-1.5 text-left text-xs text-muted-foreground transition-colors hover:bg-fill-hover"
			>
				<LuHistory className="size-3.5 shrink-0" />
				<span className="truncate">
					{t({ message: `Continued from the ${last.label} chat` })}
				</span>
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
