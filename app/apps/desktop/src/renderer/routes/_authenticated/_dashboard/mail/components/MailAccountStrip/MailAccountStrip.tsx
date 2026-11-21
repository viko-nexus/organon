import { useLingui } from "@lingui/react/macro";
import { LuInbox, LuPlus, LuSettings } from "react-icons/lu";
import { MailAccountAvatar } from "renderer/components/MailAccountAvatar";
import type { MailAccount } from "shared/mail/settings";
import { MailStripButton } from "./components/MailStripButton";

export function MailAccountStrip({
	accounts,
	avatars,
	unread,
	problems,
	selectedAccountId,
	onSelect,
	onAdd,
	onSettings,
}: {
	accounts: MailAccount[];
	avatars: Record<string, string | null>;
	unread: { total: number; byAccount: Record<string, number> };
	problems: Record<string, string | null>;
	selectedAccountId: string | null;
	onSelect: (accountId: string | null) => void;
	onAdd: () => void;
	onSettings: () => void;
}) {
	const { t } = useLingui();
	const withUnread = (name: string, unread: number) =>
		unread > 0 ? t({ message: `${name}, ${unread} unread` }) : name;
	const allInboxes = t({ message: "All inboxes" });
	const addAccount = t({ message: "Add account" });
	const mailSettings = t({ message: "Mail settings" });

	return (
		<nav
			aria-label={t({ message: "Mail accounts" })}
			className="flex w-14 shrink-0 flex-col items-center gap-2 border-r border-border py-3"
		>
			<MailStripButton
				label={withUnread(allInboxes, unread.total)}
				count={unread.total}
				isSelected={selectedAccountId === null}
				onClick={() => onSelect(null)}
			>
				<LuInbox className="size-5 text-muted-foreground" />
			</MailStripButton>
			{accounts.map((account) => {
				const count = unread.byAccount[account.id] ?? 0;
				const problem = problems[account.id] ?? null;
				return (
					<MailStripButton
						key={account.id}
						label={withUnread(account.email, count)}
						detail={problem}
						count={count}
						hasProblem={problem !== null}
						isSelected={selectedAccountId === account.id}
						onClick={() => onSelect(account.id)}
					>
						<MailAccountAvatar
							email={account.email}
							name={account.name}
							avatar={avatars[account.id] ?? null}
							className="size-6"
						/>
					</MailStripButton>
				);
			})}
			<MailStripButton
				label={addAccount}
				count={0}
				isSelected={false}
				onClick={onAdd}
			>
				<LuPlus className="size-4 text-muted-foreground" />
			</MailStripButton>
			<div className="flex-1" />
			<MailStripButton
				label={mailSettings}
				count={0}
				isSelected={false}
				onClick={onSettings}
			>
				<LuSettings
					className="size-4 text-muted-foreground"
					strokeWidth={1.5}
				/>
			</MailStripButton>
		</nav>
	);
}
