import { electronTrpc } from "renderer/lib/electron-trpc";

/** Unread mail in every inbox; MailController keeps it current. */
export function useMailUnread() {
	const { data } = electronTrpc.mail.unread.useQuery(undefined, {
		staleTime: Number.POSITIVE_INFINITY,
	});
	return data ?? { total: 0, byAccount: {} as Record<string, number> };
}
