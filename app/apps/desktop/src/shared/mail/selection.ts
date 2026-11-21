import type { MailAddress } from "./types";

export interface MailRef {
	accountId: string;
	folder: string;
	uid: number;
}

/** One email as a string, for selection sets. The folder may contain bars. */
export function mailKey(ref: MailRef): string {
	return `${ref.accountId}|${ref.folder}|${ref.uid}`;
}

export function parseMailKey(key: string): MailRef {
	const first = key.indexOf("|");
	const last = key.lastIndexOf("|");
	return {
		accountId: key.slice(0, first),
		folder: key.slice(first + 1, last),
		uid: Number(key.slice(last + 1)),
	};
}

export interface MailSelectionState {
	selected: Set<string>;
	anchor: string | null;
}

/** toggle: ⌘-click. range: Shift-click, from the anchor to the clicked email. */
export function clickSelection(
	state: MailSelectionState,
	visibleKeys: string[],
	key: string,
	mode: "toggle" | "range",
): MailSelectionState {
	const selected = new Set(state.selected);
	if (mode === "range" && state.anchor) {
		const from = visibleKeys.indexOf(state.anchor);
		const to = visibleKeys.indexOf(key);
		if (from !== -1 && to !== -1) {
			const [start, end] = from < to ? [from, to] : [to, from];
			for (const item of visibleKeys.slice(start, end + 1)) selected.add(item);
			return { selected, anchor: state.anchor };
		}
	}
	if (mode === "range") {
		selected.add(key);
	} else if (selected.has(key)) {
		selected.delete(key);
	} else {
		selected.add(key);
	}
	return { selected, anchor: key };
}

/** Bulk actions go out as one IMAP command per account and folder. */
export function groupByMailbox(
	keys: Iterable<string>,
): { accountId: string; folder: string; uids: number[] }[] {
	const groups = new Map<
		string,
		{ accountId: string; folder: string; uids: number[] }
	>();
	for (const key of keys) {
		const ref = parseMailKey(key);
		const id = `${ref.accountId}|${ref.folder}`;
		const group = groups.get(id) ?? {
			accountId: ref.accountId,
			folder: ref.folder,
			uids: [],
		};
		group.uids.push(ref.uid);
		groups.set(id, group);
	}
	return [...groups.values()];
}

export const MAIL_SORT_ORDERS = [
	"newest",
	"oldest",
	"sender",
	"unread",
] as const;
export type MailSortOrder = (typeof MAIL_SORT_ORDERS)[number];

export const MAIL_LIST_FILTERS = ["all", "unread", "flagged"] as const;
export type MailListFilter = (typeof MAIL_LIST_FILTERS)[number];

const time = (date: string | null) => Date.parse(date ?? "") || 0;
const senderName = (from: MailAddress | null) =>
	(from?.name || from?.address || "").toLocaleLowerCase();

export function sortMailSummaries<
	T extends { date: string | null; seen: boolean; from: MailAddress | null },
>(list: T[], order: MailSortOrder): T[] {
	const byNewest = (a: T, b: T) => time(b.date) - time(a.date);
	const sorted = [...list];
	switch (order) {
		case "oldest":
			return sorted.sort((a, b) => time(a.date) - time(b.date));
		case "sender":
			return sorted.sort(
				(a, b) =>
					senderName(a.from).localeCompare(senderName(b.from)) ||
					byNewest(a, b),
			);
		case "unread":
			return sorted.sort(
				(a, b) => Number(a.seen) - Number(b.seen) || byNewest(a, b),
			);
		default:
			return sorted.sort(byNewest);
	}
}
