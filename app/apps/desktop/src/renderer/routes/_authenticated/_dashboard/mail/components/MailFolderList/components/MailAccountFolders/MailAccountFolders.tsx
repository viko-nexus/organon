import { useLingui } from "@lingui/react/macro";
import { Tooltip, TooltipContent, TooltipTrigger } from "@organon/ui/tooltip";
import type { ElementType } from "react";
import {
	LuArchive,
	LuFile,
	LuFolder,
	LuInbox,
	LuMails,
	LuSend,
	LuShieldAlert,
	LuTrash2,
	LuTriangleAlert,
} from "react-icons/lu";
import { MailAccountAvatar } from "renderer/components/MailAccountAvatar";
import { useMailAvatars } from "renderer/hooks/useMailAvatars";
import { useMailUnread } from "renderer/hooks/useMailUnread";
import { electronTrpc } from "renderer/lib/electron-trpc";
import { useMailUiStore } from "renderer/stores/mail-ui";
import type { MailFolderRole } from "shared/mail/folders";
import type { MailAccount } from "shared/mail/settings";
import { MailFolderButton } from "../MailFolderButton";

const ROLE_ICONS: Record<
	MailFolderRole,
	ElementType<{ className?: string }>
> = {
	inbox: LuInbox,
	sent: LuSend,
	drafts: LuFile,
	trash: LuTrash2,
	junk: LuShieldAlert,
	archive: LuArchive,
	all: LuMails,
};

export function MailAccountFolders({
	account,
	selected,
	onSelect,
}: {
	account: MailAccount;
	selected: { accountId: string | null; folder: string };
	onSelect: (accountId: string, folder: string) => void;
}) {
	const { t } = useLingui();
	const unread = useMailUnread();
	const avatar = useMailAvatars([account])[account.id] ?? null;
	const error = useMailUiStore((state) => state.errors[account.id] ?? null);
	const { data: folders, error: listError } =
		electronTrpc.mail.folders.useQuery(
			{ accountId: account.id },
			{ staleTime: 5 * 60_000, retry: false },
		);
	const problem = error ?? listError?.message ?? null;
	return (
		<div className="space-y-0.5">
			<div className="flex items-center gap-1.5 px-2 pt-3 pb-1 text-[11px] font-medium text-muted-foreground">
				<MailAccountAvatar
					email={account.email}
					name={account.name}
					avatar={avatar}
					className="size-5 text-[9px]"
				/>
				<span className="truncate">{account.email}</span>
				{problem && (
					<Tooltip delayDuration={200}>
						<TooltipTrigger asChild>
							<LuTriangleAlert className="size-3.5 shrink-0 text-amber-500" />
						</TooltipTrigger>
						<TooltipContent side="right" className="max-w-72">
							{problem}
						</TooltipContent>
					</Tooltip>
				)}
			</div>
			{(
				folders ?? [{ path: "INBOX", name: "INBOX", role: "inbox" as const }]
			).map((folder) => (
				<MailFolderButton
					key={folder.path}
					label={
						folder.role === "inbox" ? t({ message: "Inbox" }) : folder.name
					}
					icon={folder.role ? ROLE_ICONS[folder.role] : LuFolder}
					count={
						folder.role === "inbox" ? unread.byAccount[account.id] : undefined
					}
					isSelected={
						selected.accountId === account.id && selected.folder === folder.path
					}
					onClick={() => onSelect(account.id, folder.path)}
				/>
			))}
		</div>
	);
}
