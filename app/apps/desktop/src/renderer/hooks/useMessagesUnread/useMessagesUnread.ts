import { electronTrpc } from "renderer/lib/electron-trpc";
import type { MessagesBadgeState } from "shared/messages/unread";

const NONE: MessagesBadgeState = { count: 0, dot: false };

/** Unread Messages in every window; MessagesController keeps it current. */
export function useMessagesUnread(): MessagesBadgeState {
	const { data } = electronTrpc.messages.unread.useQuery(undefined, {
		staleTime: Number.POSITIVE_INFINITY,
	});
	return data ?? NONE;
}
