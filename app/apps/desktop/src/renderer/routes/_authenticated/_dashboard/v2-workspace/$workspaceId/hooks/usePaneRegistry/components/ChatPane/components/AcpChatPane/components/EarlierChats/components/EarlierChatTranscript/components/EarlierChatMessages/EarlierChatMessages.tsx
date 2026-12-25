import { Trans, useLingui } from "@lingui/react/macro";
import type { SessionClient } from "@organon/chat/client";
import { useChatSession } from "@organon/chat/react";
import { useEffect, useMemo } from "react";
import type { EarlierChat } from "renderer/routes/_authenticated/_dashboard/v2-workspace/$workspaceId/types";
import { useChatModule } from "renderer/stores/chat-module";
import {
	earlierChatMessages,
	omittedMessageIds,
} from "../../../../utils/earlierChatMessages";
import { EarlierChatTimeline } from "./components/EarlierChatTimeline";

export function EarlierChatMessages({
	chat,
	client,
}: {
	chat: EarlierChat;
	client: SessionClient;
}) {
	const { t } = useLingui();
	const shared = useChatModule("transcripts");
	const session = useChatSession({ client, sendEnabled: false });
	const omitted = omittedMessageIds(session.snapshot).join(",");
	const { requestItemBodies } = session;
	useEffect(() => {
		if (omitted) requestItemBodies(omitted.split(","));
	}, [omitted, requestItemBodies]);
	const messages = useMemo(
		() => earlierChatMessages(session.snapshot),
		[session.snapshot],
	);
	return (
		<section
			className="flex flex-col gap-2 py-2"
			data-earlier-chat={chat.sessionId}
		>
			<h3 className="text-xs font-medium text-muted-foreground">
				{chat.label}
			</h3>
			{session.status === "loading" ? (
				<p className="text-xs text-muted-foreground">
					<Trans>Loading earlier messages…</Trans>
				</p>
			) : messages.length === 0 ? (
				<p className="text-xs text-muted-foreground">
					<Trans>This earlier chat is no longer available.</Trans>
				</p>
			) : shared ? (
				<EarlierChatTimeline
					chatId={chat.sessionId}
					snapshot={session.snapshot}
					requestItemBodies={requestItemBodies}
				/>
			) : (
				messages.map((message) => (
					<div key={message.id} className="text-sm">
						<span className="mr-1.5 text-xs font-medium text-muted-foreground">
							{message.role === "user" ? t({ message: "You" }) : chat.label}
						</span>
						<span className="whitespace-pre-wrap break-words">
							{message.text}
						</span>
					</div>
				))
			)}
		</section>
	);
}
