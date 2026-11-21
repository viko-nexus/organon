import { electronTrpc } from "renderer/lib/electron-trpc";
import type { MailAccount } from "shared/mail/settings";

/** Chosen photos by account id; accounts without one are absent. */
export function useMailAvatars(
	accounts: MailAccount[],
): Record<string, string> {
	const { data } = electronTrpc.mail.avatars.useQuery(
		{ accountIds: accounts.map((account) => account.id) },
		{ enabled: accounts.length > 0, staleTime: Number.POSITIVE_INFINITY },
	);
	return data ?? {};
}
