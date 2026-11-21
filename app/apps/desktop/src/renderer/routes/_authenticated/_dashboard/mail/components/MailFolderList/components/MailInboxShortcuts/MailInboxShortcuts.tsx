import { MailAccountAvatar } from "renderer/components/MailAccountAvatar";
import type { MailAccount } from "shared/mail/settings";

/** Each account's inbox, shown while all inboxes are open. */
export function MailInboxShortcuts({
	accounts,
	avatars,
	unread,
	onSelect,
}: {
	accounts: MailAccount[];
	avatars: Record<string, string | null>;
	unread: Record<string, number>;
	onSelect: (accountId: string, folder: string) => void;
}) {
	return (
		<div className="space-y-0.5">
			{accounts.map((account) => {
				const count = unread[account.id] ?? 0;
				return (
					<button
						key={account.id}
						type="button"
						onClick={() => onSelect(account.id, "INBOX")}
						className="flex h-8 w-full items-center gap-2 rounded-md px-2 text-[13px] text-muted-foreground transition-colors hover:bg-fill-hover hover:text-foreground"
					>
						<MailAccountAvatar
							email={account.email}
							name={account.name}
							avatar={avatars[account.id] ?? null}
							className="size-5 text-[9px]"
						/>
						<span className="flex-1 truncate text-left">{account.email}</span>
						{count > 0 && (
							<span className="text-[11px] tabular-nums text-muted-foreground">
								{count}
							</span>
						)}
					</button>
				);
			})}
		</div>
	);
}
