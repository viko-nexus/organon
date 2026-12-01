import {
	displayText,
	hasOmittedBody,
	type SessionSnapshot,
	userMessageText,
} from "@organon/chat/core";
import type { UserMessage } from "@organon/chat/protocol";

export interface EarlierChatMessage {
	id: string;
	role: "user" | "agent";
	text: string;
}

/** What was said in a chat, in order: tool calls and plans are left out. */
export function earlierChatMessages(
	snapshot: SessionSnapshot,
): EarlierChatMessage[] {
	return [...snapshot.items.values()]
		.map(({ item }) => item)
		.sort((left, right) => left.startedAtMs - right.startedAtMs)
		.flatMap((item): EarlierChatMessage[] => {
			if (item.kind === "user_message" && (item as UserMessage).queued) {
				return [];
			}
			const text =
				item.kind === "user_message"
					? userMessageText(item as UserMessage).trim()
					: item.kind === "agent_message"
						? displayText(snapshot, item.id).trim()
						: "";
			if (!text) return [];
			return [
				{
					id: item.id,
					role: item.kind === "user_message" ? "user" : "agent",
					text,
				},
			];
		});
}

/** Messages whose text the seed left out, to fetch before showing them. */
export function omittedMessageIds(snapshot: SessionSnapshot): string[] {
	return [...snapshot.items.values()]
		.map(({ item }) => item)
		.filter(
			(item) =>
				(item.kind === "user_message" || item.kind === "agent_message") &&
				hasOmittedBody(item),
		)
		.map((item) => item.id);
}
