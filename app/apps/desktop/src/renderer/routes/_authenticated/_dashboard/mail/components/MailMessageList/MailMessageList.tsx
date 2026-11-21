import { Trans, useLingui } from "@lingui/react/macro";
import { Button } from "@organon/ui/button";
import { Input } from "@organon/ui/input";
import { Spinner } from "@organon/ui/spinner";
import {
	type KeyboardEvent,
	type MouseEvent,
	useEffect,
	useState,
} from "react";
import { useMailAvatars } from "renderer/hooks/useMailAvatars";
import { electronTrpc } from "renderer/lib/electron-trpc";
import { useMailUiStore } from "renderer/stores/mail-ui";
import {
	clickSelection,
	groupByMailbox,
	type MailSelectionState,
	mailKey,
	parseMailKey,
	sortMailSummaries,
} from "shared/mail/selection";
import type { MailAccount } from "shared/mail/settings";
import type { MailSummary } from "shared/mail/types";
import { useMailLayoutStore } from "../../stores/mailLayoutStore";
import { MailListRow } from "./components/MailListRow";
import {
	type MailBulkAction,
	MailListToolbar,
} from "./components/MailListToolbar";

const PAGE = 50;
const SEARCH_DELAY_MS = 400;
const EMPTY_SELECTION: MailSelectionState = {
	selected: new Set(),
	anchor: null,
};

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
	const utils = electronTrpc.useUtils();
	const opened = useMailUiStore((state) => state.selected);
	const open = useMailUiStore((state) => state.select);
	const [draftQuery, setDraftQuery] = useState("");
	const [query, setQuery] = useState("");
	const filter = useMailLayoutStore((state) => state.filter);
	const setFilter = useMailLayoutStore((state) => state.setFilter);
	const sort = useMailLayoutStore((state) => state.sort);
	const setSort = useMailLayoutStore((state) => state.setSort);
	const [limit, setLimit] = useState(PAGE);
	const [selection, setSelection] = useState(EMPTY_SELECTION);
	const [isBusy, setIsBusy] = useState(false);
	const [actionError, setActionError] = useState<string | null>(null);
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
				{ ...box, query: query || undefined, filter, limit },
				{ staleTime: 30_000, retry: false },
			),
		),
	);
	const isLoading = results.some((result) => result.isLoading);
	const failure = results.find((result) => result.error)?.error ?? null;
	const hasMore = results.some((result) => result.data?.hasMore);
	const messages: MailSummary[] = sortMailSummaries(
		results.flatMap((result) => result.data?.messages ?? []),
		sort,
	);
	const keys = messages.map(mailKey);
	const checked = new Set(keys.filter((key) => selection.selected.has(key)));
	const avatars = useMailAvatars(accounts);
	const accountOf = (id: string) => {
		const account = accounts.find((item) => item.id === id);
		return account
			? {
					email: account.email,
					name: account.name,
					avatar: avatars[id] ?? null,
				}
			: null;
	};

	const setSeen = electronTrpc.mail.setSeen.useMutation();
	const move = electronTrpc.mail.move.useMutation();

	const runBulk = async (action: MailBulkAction) => {
		if (checked.size === 0) return;
		setIsBusy(true);
		setActionError(null);
		try {
			for (const group of groupByMailbox(checked)) {
				if (action === "read" || action === "unread") {
					await setSeen.mutateAsync({ ...group, seen: action === "read" });
				} else {
					await move.mutateAsync({ ...group, to: action });
				}
			}
			if (
				(action === "archive" || action === "trash") &&
				opened &&
				checked.has(mailKey(opened))
			) {
				open(null);
			}
			setSelection(EMPTY_SELECTION);
		} catch (error) {
			setActionError(error instanceof Error ? error.message : String(error));
		} finally {
			setIsBusy(false);
			void utils.mail.messages.invalidate();
		}
	};

	const onRowClick = (key: string, event: MouseEvent) => {
		if (event.metaKey || event.ctrlKey) {
			setSelection((state) => clickSelection(state, keys, key, "toggle"));
		} else if (event.shiftKey) {
			setSelection((state) => clickSelection(state, keys, key, "range"));
		} else {
			setSelection({ selected: new Set(), anchor: key });
			open(parseMailKey(key));
		}
	};

	const onCheck = (key: string, event: MouseEvent) => {
		event.preventDefault();
		setSelection((state) =>
			clickSelection(state, keys, key, event.shiftKey ? "range" : "toggle"),
		);
	};

	const toggleAll = () =>
		setSelection((state) =>
			checked.size === keys.length
				? EMPTY_SELECTION
				: { selected: new Set(keys), anchor: state.anchor },
		);

	const onKeyDown = (event: KeyboardEvent) => {
		const target = event.target as HTMLElement;
		if (target.tagName === "INPUT") return;
		if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "a") {
			event.preventDefault();
			setSelection((state) => ({
				selected: new Set(keys),
				anchor: state.anchor,
			}));
		} else if (
			(event.key === "Delete" || event.key === "Backspace") &&
			checked.size > 0
		) {
			event.preventDefault();
			void runBulk("trash");
		} else if (event.key === "Escape" && checked.size > 0) {
			setSelection(EMPTY_SELECTION);
		}
	};

	return (
		// biome-ignore lint/a11y/noStaticElementInteractions: keyboard shortcuts for the list
		<div
			className="flex h-full min-h-0 flex-col outline-none"
			tabIndex={-1}
			onKeyDown={onKeyDown}
		>
			<div className="border-b border-border p-2">
				<Input
					aria-label={t({ message: "Search mail" })}
					placeholder={t({ message: "Search mail" })}
					value={draftQuery}
					onChange={(event) => setDraftQuery(event.target.value)}
					className="h-8"
				/>
			</div>
			<MailListToolbar
				checkedCount={checked.size}
				visibleCount={keys.length}
				filter={filter}
				sort={sort}
				isBusy={isBusy}
				onToggleAll={toggleAll}
				onFilter={(next) => {
					setFilter(next);
					setLimit(PAGE);
					setSelection(EMPTY_SELECTION);
				}}
				onSort={setSort}
				onBulk={(action) => void runBulk(action)}
			/>
			{actionError && (
				<p className="border-b border-border px-3 py-2 text-xs text-destructive">
					{actionError}
				</p>
			)}
			<div className="min-h-0 flex-1 overflow-y-auto">
				{isLoading && messages.length === 0 ? (
					<div className="flex justify-center p-6">
						<Spinner className="size-5" />
					</div>
				) : failure && messages.length === 0 ? (
					<p className="whitespace-pre-wrap p-4 text-sm text-muted-foreground">
						{failure.message}
					</p>
				) : messages.length === 0 ? (
					<p className="p-4 text-sm text-muted-foreground">
						{query || filter !== "all" ? (
							<Trans>No mail matches.</Trans>
						) : (
							<Trans>No mail here.</Trans>
						)}
					</p>
				) : (
					<>
						<ul>
							{messages.map((message) => {
								const key = mailKey(message);
								return (
									<MailListRow
										key={key}
										message={message}
										account={
											!accountId && accounts.length > 1
												? accountOf(message.accountId)
												: null
										}
										isOpen={opened !== null && mailKey(opened) === key}
										isChecked={checked.has(key)}
										onClick={(event) => onRowClick(key, event)}
										onCheck={(event) => onCheck(key, event)}
									/>
								);
							})}
						</ul>
						{hasMore && (
							<div className="flex justify-center p-3">
								<Button
									size="sm"
									variant="outline"
									disabled={isLoading}
									onClick={() =>
										setLimit((current) => Math.min(current + PAGE, 500))
									}
								>
									{isLoading ? (
										<Trans>Loading…</Trans>
									) : (
										<Trans>Load more</Trans>
									)}
								</Button>
							</div>
						)}
					</>
				)}
			</div>
		</div>
	);
}
