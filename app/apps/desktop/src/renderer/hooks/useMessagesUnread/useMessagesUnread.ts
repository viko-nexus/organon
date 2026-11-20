import { electronTrpc } from "renderer/lib/electron-trpc";

/** Unread Messages in every window; MessagesController keeps it current. */
export function useMessagesUnread(): number {
	const { data } = electronTrpc.messages.unread.useQuery(undefined, {
		staleTime: Number.POSITIVE_INFINITY,
	});
	return data ?? 0;
}
