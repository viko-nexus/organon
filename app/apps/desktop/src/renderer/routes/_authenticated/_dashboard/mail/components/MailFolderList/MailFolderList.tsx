import { Trans, useLingui } from "@lingui/react/macro";
import { LuInbox, LuPlus } from "react-icons/lu";
import { useMailUnread } from "renderer/hooks/useMailUnread";
import type { MailAccount } from "shared/mail/settings";
import { MailAccountFolders } from "./components/MailAccountFolders";
import { MailFolderButton } from "./components/MailFolderButton";

export function MailFolderList({
	accounts,
	selected,
	onSelect,
	onAddAccount,
}: {
	accounts: MailAccount[];
	selected: { accountId: string | null; folder: string };
	onSelect: (accountId: string | null, folder: string) => void;
	onAddAccount: () => void;
}) {
	const { t } = useLingui();
	const unread = useMailUnread();
	return (
		<nav
			aria-label={t({ message: "Mail folders" })}
			className="h-full overflow-y-auto p-2"
		>
			<MailFolderButton
				label={t({ message: "All inboxes" })}
				icon={LuInbox}
				count={unread.total}
				isSelected={selected.accountId === null}
				onClick={() => onSelect(null, "INBOX")}
			/>
			{accounts.map((account) => (
				<MailAccountFolders
					key={account.id}
					account={account}
					selected={selected}
					onSelect={onSelect}
				/>
			))}
			{accounts.length === 0 && (
				<p className="px-2 pt-3 text-xs text-muted-foreground">
					<Trans>No accounts yet.</Trans>
				</p>
			)}
			<div className="mt-2 border-t border-border pt-2">
				<MailFolderButton
					label={t({ message: "Add account" })}
					icon={LuPlus}
					isSelected={false}
					onClick={onAddAccount}
				/>
			</div>
		</nav>
	);
}
