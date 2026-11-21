import {
	MAIL_LIST_FILTERS,
	MAIL_SORT_ORDERS,
	type MailListFilter,
	type MailSortOrder,
} from "shared/mail/selection";
import { create } from "zustand";
import { persist } from "zustand/middleware";

export const MAIL_FOLDERS_WIDTH = { default: 224, min: 160, max: 360 } as const;
export const MAIL_LIST_WIDTH = { default: 360, min: 260, max: 720 } as const;

interface MailLayoutState {
	foldersWidth: number;
	listWidth: number;
	filter: MailListFilter;
	sort: MailSortOrder;
	setFoldersWidth: (width: number) => void;
	setListWidth: (width: number) => void;
	setFilter: (filter: MailListFilter) => void;
	setSort: (sort: MailSortOrder) => void;
}

const isOneOf = <T extends string>(
	values: readonly T[],
	value: unknown,
): value is T => values.includes(value as T);

const clamp = (value: number, range: { min: number; max: number }) =>
	Math.max(range.min, Math.min(range.max, value));

/** Two widths, the list filter and the sort order: a fixed-size singleton. */
export const useMailLayoutStore = create<MailLayoutState>()(
	persist(
		(set) => ({
			foldersWidth: MAIL_FOLDERS_WIDTH.default,
			listWidth: MAIL_LIST_WIDTH.default,
			filter: "all",
			sort: "newest",
			setFoldersWidth: (width) =>
				set({ foldersWidth: clamp(width, MAIL_FOLDERS_WIDTH) }),
			setListWidth: (width) =>
				set({ listWidth: clamp(width, MAIL_LIST_WIDTH) }),
			setFilter: (filter) => set({ filter }),
			setSort: (sort) => set({ sort }),
		}),
		{
			name: "mail-layout",
			version: 1,
			partialize: (state) => ({
				foldersWidth: state.foldersWidth,
				listWidth: state.listWidth,
				filter: state.filter,
				sort: state.sort,
			}),
			merge: (persisted, current) => {
				const saved = (persisted ?? {}) as Partial<MailLayoutState>;
				return {
					...current,
					...saved,
					filter: isOneOf(MAIL_LIST_FILTERS, saved.filter)
						? saved.filter
						: current.filter,
					sort: isOneOf(MAIL_SORT_ORDERS, saved.sort)
						? saved.sort
						: current.sort,
				};
			},
		},
	),
);
