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
import type { Editor } from "@tiptap/react";
import { useEffect, useRef, useState } from "react";
import {
	LuChevronDown,
	LuChevronRight,
	LuPaperclip,
	LuX,
} from "react-icons/lu";
import { mailFailureText } from "renderer/components/MailAccountDialog";
import { useMailSettings } from "renderer/hooks/useMailSettings";
import { electronTrpc } from "renderer/lib/electron-trpc";
import { type MailDraft, useMailUiStore } from "renderer/stores/mail-ui";
import type { MailAccount } from "shared/mail/settings";
import { MailBody } from "../MailBody";
import { MailEditor } from "./components/MailEditor";

const splitAddresses = (value: string) =>
	value
		.split(/[,;\n]/)
		.map((item) => item.trim())
		.filter(Boolean);

export function MailComposeDialog({ accounts }: { accounts: MailAccount[] }) {
	const { t } = useLingui();
	const { settings } = useMailSettings();
	const draft = useMailUiStore((state) => state.draft);
	const closeCompose = useMailUiStore((state) => state.closeCompose);
	const [form, setForm] = useState<MailDraft | null>(null);
	const [attachments, setAttachments] = useState<
		{ id: string; filename: string; size: number }[]
	>([]);
	const [error, setError] = useState<string | null>(null);
	const [showQuote, setShowQuote] = useState(false);
	const toRef = useRef<HTMLInputElement>(null);
	const editorRef = useRef<Editor | null>(null);
	useEffect(() => {
		setForm(
			draft
				? { ...draft, accountId: draft.accountId ?? accounts[0]?.id ?? null }
				: null,
		);
		setAttachments([]);
		setError(null);
		setShowQuote(false);
	}, [draft, accounts]);
	const quote = form?.quote ?? null;
	const { data: original } = electronTrpc.mail.message.useQuery(
		quote
			? { accountId: quote.accountId, folder: quote.folder, uid: quote.uid }
			: { accountId: "", folder: "", uid: 1 },
		{ enabled: quote !== null, staleTime: 5 * 60_000, retry: false },
	);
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
		setForm((current) => (current ? { ...current, ...changes } : current));
	const to = splitAddresses(form.to);
	const canSend = form.accountId !== null && to.length > 0 && !send.isPending;
	const title =
		quote?.mode === "reply"
			? t({ message: "Reply" })
			: quote?.mode === "forward"
				? t({ message: "Forward" })
				: t({ message: "New email" });
	const forwardedFiles =
		quote?.mode === "forward" ? (original?.attachments ?? []) : [];

	return (
		<Dialog open onOpenChange={(open) => !open && closeCompose()}>
			<DialogContent
				className="flex h-[85vh] max-h-[85vh] flex-col sm:max-w-3xl"
				onOpenAutoFocus={(event) => {
					event.preventDefault();
					if (quote?.mode === "reply")
						editorRef.current?.commands.focus("start");
					else toRef.current?.focus();
				}}
			>
				<DialogHeader>
					<DialogTitle>{title}</DialogTitle>
				</DialogHeader>
				<div className="flex min-h-0 flex-1 flex-col gap-2">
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
						ref={toRef}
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
					<MailEditor
						key={
							draft ? `${draft.subject}:${draft.quote?.uid ?? "new"}` : "none"
						}
						initialHtml={form.html ?? ""}
						autoFocus={false}
						onReady={(editor) => {
							editorRef.current = editor;
							if (quote?.mode === "reply") editor.commands.focus("start");
						}}
						onChange={({ html, text }) => update({ html, text })}
						className="min-h-40 flex-1"
					/>
					{quote && (
						<div className="flex min-h-0 flex-col rounded-md border border-border">
							<button
								type="button"
								onClick={() => setShowQuote((shown) => !shown)}
								className="flex items-center gap-1.5 px-3 py-2 text-left text-xs text-muted-foreground hover:text-foreground"
							>
								{showQuote ? (
									<LuChevronDown className="size-3.5" />
								) : (
									<LuChevronRight className="size-3.5" />
								)}
								<span className="truncate">
									{quote.mode === "reply" ? (
										<Trans>Quoted email, added below your message</Trans>
									) : (
										<Trans>Forwarded email, added below your message</Trans>
									)}
								</span>
							</button>
							{showQuote && original && (
								<div className="flex h-64 min-h-0 flex-col border-t border-border">
									<MailBody
										html={original.html}
										text={original.text}
										allowRemoteImages={settings.loadRemoteImages}
									/>
								</div>
							)}
						</div>
					)}
					{(attachments.length > 0 || forwardedFiles.length > 0) && (
						<div className="flex flex-wrap gap-1.5">
							{forwardedFiles.map((file) => (
								<span
									key={`forwarded-${file.index}`}
									className="flex items-center gap-1 rounded-md border border-border px-2 py-1 text-xs text-muted-foreground"
								>
									<LuPaperclip className="size-3" />
									<span className="max-w-48 truncate">{file.filename}</span>
								</span>
							))}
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
								html: form.text.trim() ? form.html : undefined,
								attachmentIds: attachments.map((attachment) => attachment.id),
								inReplyTo: form.inReplyTo,
								references: form.references,
								quote: form.quote,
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
