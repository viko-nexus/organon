import { Trans, useLingui } from "@lingui/react/macro";
import { Button } from "@organon/ui/button";
import {
	Dialog,
	DialogContent,
	DialogFooter,
	DialogHeader,
	DialogTitle,
} from "@organon/ui/dialog";
import { Input } from "@organon/ui/input";
import {
	Select,
	SelectContent,
	SelectItem,
	SelectTrigger,
	SelectValue,
} from "@organon/ui/select";
import { Textarea } from "@organon/ui/textarea";
import { useEffect, useState } from "react";
import { LuPaperclip, LuX } from "react-icons/lu";
import { mailFailureText } from "renderer/components/MailAccountDialog";
import { electronTrpc } from "renderer/lib/electron-trpc";
import { type MailDraft, useMailUiStore } from "renderer/stores/mail-ui";
import type { MailAccount } from "shared/mail/settings";

const splitAddresses = (value: string) =>
	value
		.split(/[,;\n]/)
		.map((item) => item.trim())
		.filter(Boolean);

export function MailComposeDialog({ accounts }: { accounts: MailAccount[] }) {
	const { t } = useLingui();
	const draft = useMailUiStore((state) => state.draft);
	const closeCompose = useMailUiStore((state) => state.closeCompose);
	const [form, setForm] = useState<MailDraft | null>(null);
	const [attachments, setAttachments] = useState<
		{ id: string; filename: string; size: number }[]
	>([]);
	const [error, setError] = useState<string | null>(null);
	useEffect(() => {
		setForm(
			draft
				? { ...draft, accountId: draft.accountId ?? accounts[0]?.id ?? null }
				: null,
		);
		setAttachments([]);
		setError(null);
	}, [draft, accounts]);
	const pick = electronTrpc.mail.pickAttachments.useMutation({
		onSuccess: (picked) => setAttachments((current) => [...current, ...picked]),
	});
	const send = electronTrpc.mail.send.useMutation({
		onSuccess: (result) => {
			if (result.ok) {
				closeCompose();
				return;
			}
			setError(
				mailFailureText(result, {
					refused: t({
						message:
							"The mail server refused the saved password. Update it in Settings › Mail.",
					}),
					unreachable: t({ message: "Could not reach the mail server." }),
				}),
			);
		},
		onError: (failure) => setError(failure.message),
	});

	if (!form) return null;
	const update = (changes: Partial<MailDraft>) =>
		setForm({ ...form, ...changes });
	const to = splitAddresses(form.to);
	const canSend = form.accountId !== null && to.length > 0 && !send.isPending;

	return (
		<Dialog open onOpenChange={(open) => !open && closeCompose()}>
			<DialogContent className="sm:max-w-2xl">
				<DialogHeader>
					<DialogTitle>
						<Trans>New email</Trans>
					</DialogTitle>
				</DialogHeader>
				<div className="space-y-2">
					{accounts.length > 1 && (
						<Select
							value={form.accountId ?? undefined}
							onValueChange={(accountId) => update({ accountId })}
						>
							<SelectTrigger aria-label={t({ message: "From" })}>
								<SelectValue />
							</SelectTrigger>
							<SelectContent>
								{accounts.map((account) => (
									<SelectItem key={account.id} value={account.id}>
										{account.name
											? `${account.name} <${account.email}>`
											: account.email}
									</SelectItem>
								))}
							</SelectContent>
						</Select>
					)}
					<Input
						aria-label={t({ message: "To" })}
						placeholder={t({ message: "To" })}
						value={form.to}
						onChange={(event) => update({ to: event.target.value })}
					/>
					<Input
						aria-label={t({ message: "Cc" })}
						placeholder={t({ message: "Cc" })}
						value={form.cc}
						onChange={(event) => update({ cc: event.target.value })}
					/>
					<Input
						aria-label={t({ message: "Subject" })}
						placeholder={t({ message: "Subject" })}
						value={form.subject}
						onChange={(event) => update({ subject: event.target.value })}
					/>
					<Textarea
						aria-label={t({ message: "Message" })}
						className="min-h-56 font-sans"
						value={form.text}
						onChange={(event) => update({ text: event.target.value })}
					/>
					{attachments.length > 0 && (
						<div className="flex flex-wrap gap-1.5">
							{attachments.map((attachment) => (
								<span
									key={attachment.id}
									className="flex items-center gap-1 rounded-md border border-border px-2 py-1 text-xs"
								>
									<LuPaperclip className="size-3" />
									<span className="max-w-48 truncate">
										{attachment.filename}
									</span>
									<button
										type="button"
										aria-label={t({ message: `Remove ${attachment.filename}` })}
										onClick={() =>
											setAttachments((current) =>
												current.filter((item) => item.id !== attachment.id),
											)
										}
									>
										<LuX className="size-3" />
									</button>
								</span>
							))}
						</div>
					)}
					{error && (
						<p className="whitespace-pre-wrap text-xs text-destructive">
							{error}
						</p>
					)}
				</div>
				<DialogFooter className="sm:justify-between">
					<Button variant="outline" onClick={() => pick.mutate()}>
						<LuPaperclip className="size-4" />
						<Trans>Attach</Trans>
					</Button>
					<Button
						disabled={!canSend}
						onClick={() =>
							form.accountId &&
							send.mutate({
								accountId: form.accountId,
								to,
								cc: splitAddresses(form.cc),
								subject: form.subject,
								text: form.text,
								attachmentIds: attachments.map((attachment) => attachment.id),
								inReplyTo: form.inReplyTo,
								references: form.references,
							})
						}
					>
						{send.isPending ? <Trans>Sending…</Trans> : <Trans>Send</Trans>}
					</Button>
				</DialogFooter>
			</DialogContent>
		</Dialog>
	);
}
