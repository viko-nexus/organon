import { useNavigate } from "@tanstack/react-router";
import { electronTrpc } from "renderer/lib/electron-trpc";
import { useMailUiStore } from "renderer/stores/mail-ui";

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
				case "unread":
					utils.mail.unread.setData(undefined, {
						total: event.total,
						byAccount: event.byAccount,
					});
					break;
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
