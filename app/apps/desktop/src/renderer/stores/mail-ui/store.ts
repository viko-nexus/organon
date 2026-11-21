import { create } from "zustand";

export interface MailSelection {
	accountId: string;
	folder: string;
	uid: number;
}

export interface MailDraft {
	accountId: string | null;
	to: string;
	cc: string;
	subject: string;
	text: string;
	inReplyTo?: string;
	references?: string[];
}

export const EMPTY_DRAFT: MailDraft = {
	accountId: null,
	to: "",
	cc: "",
	subject: "",
	text: "",
};

interface MailUiState {
	selected: MailSelection | null;
	draft: MailDraft | null;
	/** Connection errors per account, from the watcher. */
	errors: Record<string, string | null>;
	select: (selection: MailSelection | null) => void;
	compose: (draft: MailDraft) => void;
	closeCompose: () => void;
	setError: (accountId: string, error: string | null) => void;
}

export const useMailUiStore = create<MailUiState>((set) => ({
	selected: null,
	draft: null,
	errors: {},
	select: (selected) => set({ selected }),
	compose: (draft) => set({ draft }),
	closeCompose: () => set({ draft: null }),
	setError: (accountId, error) =>
		set((state) => ({ errors: { ...state.errors, [accountId]: error } })),
}));
