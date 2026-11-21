import { Trans, useLingui } from "@lingui/react/macro";
import { useMailAvatars } from "renderer/hooks/useMailAvatars";
import { useMailUnread } from "renderer/hooks/useMailUnread";
import type { MailAccount } from "shared/mail/settings";
import { MailAccountFolders } from "./components/MailAccountFolders";
import { MailInboxShortcuts } from "./components/MailInboxShortcuts";

export function MailFolderList({
	accounts,
	selected,
	onSelect,
}: {
	accounts: MailAccount[];
	selected: { accountId: string | null; folder: string };
	onSelect: (accountId: string | null, folder: string) => void;
}) {
	const { t } = useLingui();
	const unread = useMailUnread();
	const avatars = useMailAvatars(accounts);
	const account = accounts.find((item) => item.id === selected.accountId);
	return (
		<nav
			aria-label={t({ message: "Mail folders" })}
			className="h-full overflow-y-auto p-2"
		>
			{account ? (
				<MailAccountFolders
					account={account}
					selected={selected}
					onSelect={onSelect}
				/>
			) : (
				<>
					<p className="px-2 pt-3 pb-1 text-[11px] font-medium text-muted-foreground">
						<Trans>All inboxes</Trans>
					</p>
					<MailInboxShortcuts
						accounts={accounts}
						avatars={avatars}
						unread={unread.byAccount}
						onSelect={onSelect}
					/>
				</>
			)}
		</nav>
	);
}
