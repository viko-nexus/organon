import { Trans, useLingui } from "@lingui/react/macro";
import { formatClockTime, formatDateTime } from "@organon/i18n/format";
import { Input } from "@organon/ui/input";
import { Spinner } from "@organon/ui/spinner";
import { cn } from "@organon/ui/utils";
import { useEffect, useState } from "react";
import { mailErrorKind } from "renderer/components/MailAccountDialog";
import { electronTrpc } from "renderer/lib/electron-trpc";
import { useMailUiStore } from "renderer/stores/mail-ui";
import type { MailAccount } from "shared/mail/settings";
import type { MailSummary } from "shared/mail/types";
import { mergeInboxes } from "shared/mail/unified";

const LIST_LIMIT = 50;
const SEARCH_DELAY_MS = 400;

function formatWhen(iso: string | null): string {
	if (!iso) return "";
	const date = new Date(iso);
	const sameDay = date.toDateString() === new Date().toDateString();
	return sameDay
		? formatClockTime(date)
		: formatDateTime(date, { day: "numeric", month: "short" });
}

export function MailMessageList({
	accounts,
	accountId,
	folder,
}: {
	accounts: MailAccount[];
	accountId: string | null;
	folder: string;
}) {
	const { t } = useLingui();
	const selected = useMailUiStore((state) => state.selected);
	const select = useMailUiStore((state) => state.select);
	const [draftQuery, setDraftQuery] = useState("");
	const [query, setQuery] = useState("");
	useEffect(() => {
		const timer = setTimeout(
			() => setQuery(draftQuery.trim()),
			SEARCH_DELAY_MS,
		);
		return () => clearTimeout(timer);
	}, [draftQuery]);

	const boxes = accountId
		? [{ accountId, folder }]
		: accounts.map((account) => ({ accountId: account.id, folder: "INBOX" }));
	const results = electronTrpc.useQueries((trpc) =>
		boxes.map((box) =>
			trpc.mail.messages(
				{ ...box, query: query || undefined },
				{ staleTime: 30_000, retry: false },
			),
		),
	);
	const isLoading = results.some((result) => result.isLoading);
	const failure = results.find((result) => result.error)?.error ?? null;
	const messages: MailSummary[] = mergeInboxes(
		results.map((result) => result.data ?? []),
		LIST_LIMIT,
	);
	const emailOf = (id: string) =>
		accounts.find((account) => account.id === id)?.email ?? "";

	return (
		<div className="flex w-[360px] shrink-0 flex-col border-r border-border">
			<div className="border-b border-border p-2">
				<Input
					aria-label={t({ message: "Search mail" })}
					placeholder={t({ message: "Search mail" })}
					value={draftQuery}
					onChange={(event) => setDraftQuery(event.target.value)}
					className="h-8"
				/>
			</div>
			<div className="min-h-0 flex-1 overflow-y-auto">
				{isLoading && messages.length === 0 ? (
					<div className="flex justify-center p-6">
						<Spinner className="size-5" />
					</div>
				) : failure && messages.length === 0 ? (
					<p className="p-4 text-sm text-muted-foreground">
						{mailErrorKind(failure) === "auth" ? (
							<Trans>
								The mail server refused the saved password. Update it in
								Settings › Mail.
							</Trans>
						) : (
							failure.message
						)}
					</p>
				) : messages.length === 0 ? (
					<p className="p-4 text-sm text-muted-foreground">
						{query ? (
							<Trans>No mail matches.</Trans>
						) : (
							<Trans>No mail here.</Trans>
						)}
					</p>
				) : (
					<ul>
						{messages.map((message) => {
							const isSelected =
								selected?.accountId === message.accountId &&
								selected.folder === message.folder &&
								selected.uid === message.uid;
							return (
								<li
									key={`${message.accountId}:${message.folder}:${message.uid}`}
								>
									<button
										type="button"
										onClick={() =>
											select({
												accountId: message.accountId,
												folder: message.folder,
												uid: message.uid,
											})
										}
										className={cn(
											"flex w-full flex-col gap-0.5 border-b border-border px-3 py-2 text-left transition-colors",
											isSelected ? "bg-fill-selected" : "hover:bg-fill-hover",
										)}
									>
										<span className="flex items-center gap-2">
											{!message.seen && (
												<span className="size-2 shrink-0 rounded-full bg-blue-500" />
											)}
											<span
												className={cn(
													"flex-1 truncate text-[13px]",
													message.seen
														? "text-muted-foreground"
														: "font-semibold",
												)}
											>
												{message.from?.name || message.from?.address || "—"}
											</span>
											<span className="shrink-0 text-[11px] text-muted-foreground">
												{formatWhen(message.date)}
											</span>
										</span>
										<span
											className={cn(
												"truncate text-[13px]",
												!message.seen && "font-medium",
											)}
										>
											{message.subject || t({ message: "(no subject)" })}
										</span>
										{!accountId && accounts.length > 1 && (
											<span className="truncate text-[11px] text-muted-foreground">
												{emailOf(message.accountId)}
											</span>
										)}
									</button>
								</li>
							);
						})}
					</ul>
				)}
			</div>
		</div>
	);
}
