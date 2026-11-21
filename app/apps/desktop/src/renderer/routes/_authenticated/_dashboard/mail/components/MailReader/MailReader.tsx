import { Trans, useLingui } from "@lingui/react/macro";
import { formatDateTime } from "@organon/i18n/format";
import { Spinner } from "@organon/ui/spinner";
import { useEffect } from "react";
import {
	LuArchive,
	LuForward,
	LuMailOpen,
	LuPaperclip,
	LuReply,
	LuReplyAll,
	LuTrash2,
} from "react-icons/lu";
import { useMailSettings } from "renderer/hooks/useMailSettings";
import { electronTrpc } from "renderer/lib/electron-trpc";
import { useMailUiStore } from "renderer/stores/mail-ui";
import {
	forwardSubject,
	replyAllRecipients,
	replySubject,
} from "shared/mail/compose";
import type { MailAccount } from "shared/mail/settings";
import type { MailAddress } from "shared/mail/types";
import { MailBody } from "../MailBody";
import { MailActionButton } from "./components/MailActionButton";

const formatAddress = (address: MailAddress) =>
	address.name ? `${address.name} <${address.address}>` : address.address;

export function MailReader({ accounts }: { accounts: MailAccount[] }) {
	const { t } = useLingui();
	const utils = electronTrpc.useUtils();
	const { settings } = useMailSettings();
	const selected = useMailUiStore((state) => state.selected);
	const select = useMailUiStore((state) => state.select);
	const compose = useMailUiStore((state) => state.compose);
	const {
		data: message,
		isLoading,
		error,
	} = electronTrpc.mail.message.useQuery(
		selected ?? { accountId: "", folder: "", uid: 1 },
		{
			enabled: selected !== null,
			staleTime: 5 * 60_000,
			retry: false,
		},
	);
	const openedAccount = message?.accountId ?? null;
	const openedUid = message?.uid ?? null;
	useEffect(() => {
		// Opening marks the email read on the server; refresh the list to match.
		if (openedAccount && openedUid !== null) {
			void utils.mail.messages.invalidate({ accountId: openedAccount });
		}
	}, [openedAccount, openedUid, utils]);
	const refreshList = () => {
		if (selected)
			void utils.mail.messages.invalidate({ accountId: selected.accountId });
	};
	const move = electronTrpc.mail.move.useMutation({
		onSuccess: () => {
			select(null);
			refreshList();
		},
	});
	const setSeen = electronTrpc.mail.setSeen.useMutation({
		onSuccess: () => {
			select(null);
			refreshList();
		},
	});
	const saveAttachment = electronTrpc.mail.saveAttachment.useMutation();
	const showInFinder = electronTrpc.external.openInFinder.useMutation();
	const account = accounts.find((item) => item.id === selected?.accountId);

	if (!selected) {
		return (
			<div className="flex flex-1 items-center justify-center text-sm text-muted-foreground">
				<Trans>Select an email to read it here.</Trans>
			</div>
		);
	}
	if (isLoading) {
		return (
			<div className="flex flex-1 items-center justify-center">
				<Spinner className="size-5" />
			</div>
		);
	}
	if (!message || !account) {
		return (
			<div className="flex flex-1 items-center justify-center p-6 text-sm text-muted-foreground">
				{error?.message ?? t({ message: "This email is no longer there." })}
			</div>
		);
	}

	const when = message.date ? formatDateTime(new Date(message.date)) : "";
	const sender = message.from ? formatAddress(message.from) : "";
	const header = t({ message: `On ${when}, ${sender} wrote:` });
	const subject = message.subject;
	const toList = message.to.map(formatAddress).join(", ");
	const forwardHeader = [
		`---------- ${t({ message: "Forwarded message" })} ---------`,
		t({ message: `From: ${sender}` }),
		t({ message: `Date: ${when}` }),
		t({ message: `Subject: ${subject}` }),
		t({ message: `To: ${toList}` }),
	].join("\n");
	const threading = {
		inReplyTo: message.messageId ?? undefined,
		references: [
			...message.references,
			...(message.messageId ? [message.messageId] : []),
		],
	};
	const reply = (all: boolean) => {
		const from = (
			message.replyTo.length > 0
				? message.replyTo
				: message.from
					? [message.from]
					: []
		).map((item) => item.address);
		const recipients = all
			? replyAllRecipients({
					me: account.email,
					from,
					to: message.to.map((item) => item.address),
					cc: message.cc.map((item) => item.address),
				})
			: { to: from, cc: [] };
		compose({
			accountId: account.id,
			to: recipients.to.join(", "),
			cc: recipients.cc.join(", "),
			subject: replySubject(message.subject),
			text: "",
			...threading,
			quote: { ...selected, mode: "reply", header },
		});
	};

	return (
		<div className="flex min-h-0 min-w-0 flex-1 flex-col">
			<div className="space-y-2 border-b border-border px-4 py-3">
				<div className="flex items-start gap-2">
					<h2 className="flex-1 text-base font-semibold">
						{message.subject || t({ message: "(no subject)" })}
					</h2>
					<div className="flex shrink-0 items-center gap-0.5">
						<MailActionButton
							label={t({ message: "Reply" })}
							icon={LuReply}
							onClick={() => reply(false)}
						/>
						<MailActionButton
							label={t({ message: "Reply all" })}
							icon={LuReplyAll}
							onClick={() => reply(true)}
						/>
						<MailActionButton
							label={t({ message: "Forward" })}
							icon={LuForward}
							onClick={() =>
								compose({
									accountId: account.id,
									to: "",
									cc: "",
									subject: forwardSubject(message.subject),
									text: "",
									quote: {
										...selected,
										mode: "forward",
										header: forwardHeader,
									},
								})
							}
						/>
						<MailActionButton
							label={t({ message: "Archive" })}
							icon={LuArchive}
							disabled={move.isPending}
							onClick={() =>
								move.mutate({
									accountId: selected.accountId,
									folder: selected.folder,
									uids: [selected.uid],
									to: "archive",
								})
							}
						/>
						<MailActionButton
							label={t({ message: "Delete" })}
							icon={LuTrash2}
							disabled={move.isPending}
							onClick={() =>
								move.mutate({
									accountId: selected.accountId,
									folder: selected.folder,
									uids: [selected.uid],
									to: "trash",
								})
							}
						/>
						<MailActionButton
							label={t({ message: "Mark as unread" })}
							icon={LuMailOpen}
							onClick={() =>
								setSeen.mutate({
									accountId: selected.accountId,
									folder: selected.folder,
									uids: [selected.uid],
									seen: false,
								})
							}
						/>
					</div>
				</div>
				<div className="text-xs text-muted-foreground">
					<div>
						<span className="font-medium text-foreground">
							{message.from ? formatAddress(message.from) : ""}
						</span>
						{message.date && (
							<span> · {formatDateTime(new Date(message.date))}</span>
						)}
					</div>
					{message.to.length > 0 && (
						<div className="truncate">
							<Trans>To:</Trans> {message.to.map(formatAddress).join(", ")}
						</div>
					)}
					{message.cc.length > 0 && (
						<div className="truncate">
							<Trans>Cc:</Trans> {message.cc.map(formatAddress).join(", ")}
						</div>
					)}
				</div>
				{(move.error || setSeen.error) && (
					<p className="text-xs text-destructive">
						{(move.error ?? setSeen.error)?.message}
					</p>
				)}
				{message.attachments.length > 0 && (
					<div className="flex flex-wrap gap-1.5">
						{message.attachments.map((attachment) => (
							<button
								key={attachment.index}
								type="button"
								onClick={() =>
									saveAttachment.mutate(
										{ ...selected, index: attachment.index },
										{ onSuccess: ({ path }) => showInFinder.mutate(path) },
									)
								}
								className="flex items-center gap-1 rounded-md border border-border px-2 py-1 text-xs hover:bg-fill-hover"
							>
								<LuPaperclip className="size-3" />
								<span className="max-w-48 truncate">{attachment.filename}</span>
							</button>
						))}
					</div>
				)}
			</div>
			<MailBody
				html={message.html}
				text={message.text}
				allowRemoteImages={settings.loadRemoteImages}
			/>
		</div>
	);
}
