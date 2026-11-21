import { useNavigate } from "@tanstack/react-router";
import { electronTrpc } from "renderer/lib/electron-trpc";
import { useMailUiStore } from "renderer/stores/mail-ui";
import { accountsWithChangedUnread } from "./utils/accountsWithChangedUnread";

/** Keeps mail settings, unread counts and lists current, and opens clicked notifications. */
export function MailController() {
	const navigate = useNavigate();
	const utils = electronTrpc.useUtils();
	electronTrpc.mail.events.useSubscription(undefined, {
		onData: (event) => {
			switch (event.type) {
				case "settings":
					void utils.mail.getSettings.invalidate();
					break;
				case "unread": {
					// A count can move without new mail (read, flagged or deleted
					// elsewhere); refresh those lists so they match the badge.
					const changed = accountsWithChangedUnread(
						utils.mail.unread.getData()?.byAccount,
						event.byAccount,
					);
					utils.mail.unread.setData(undefined, {
						total: event.total,
						byAccount: event.byAccount,
					});
					for (const accountId of changed) {
						void utils.mail.messages.invalidate({ accountId });
					}
					break;
				}
				case "changed":
					void utils.mail.messages.invalidate({ accountId: event.accountId });
					break;
				case "status":
					useMailUiStore.getState().setError(event.accountId, event.error);
					break;
				case "open":
					useMailUiStore.getState().select({
						accountId: event.accountId,
						folder: event.folder,
						uid: event.uid,
					});
					void navigate({
						to: "/mail",
						search: { account: event.accountId, folder: event.folder },
					});
					break;
			}
		},
	});
	return null;
}
