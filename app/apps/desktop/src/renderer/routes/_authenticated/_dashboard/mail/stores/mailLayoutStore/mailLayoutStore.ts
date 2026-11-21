import { create } from "zustand";
import { persist } from "zustand/middleware";

export const MAIL_FOLDERS_WIDTH = { default: 224, min: 160, max: 360 } as const;
export const MAIL_LIST_WIDTH = { default: 360, min: 260, max: 720 } as const;

interface MailLayoutState {
	foldersWidth: number;
	listWidth: number;
	setFoldersWidth: (width: number) => void;
	setListWidth: (width: number) => void;
}

const clamp = (value: number, range: { min: number; max: number }) =>
	Math.max(range.min, Math.min(range.max, value));

/** Two widths, so the stored value is a fixed-size singleton. */
export const useMailLayoutStore = create<MailLayoutState>()(
	persist(
		(set) => ({
			foldersWidth: MAIL_FOLDERS_WIDTH.default,
			listWidth: MAIL_LIST_WIDTH.default,
			setFoldersWidth: (width) =>
				set({ foldersWidth: clamp(width, MAIL_FOLDERS_WIDTH) }),
			setListWidth: (width) =>
				set({ listWidth: clamp(width, MAIL_LIST_WIDTH) }),
		}),
		{
			name: "mail-layout",
			version: 1,
			partialize: (state) => ({
				foldersWidth: state.foldersWidth,
				listWidth: state.listWidth,
			}),
		},
	),
);
