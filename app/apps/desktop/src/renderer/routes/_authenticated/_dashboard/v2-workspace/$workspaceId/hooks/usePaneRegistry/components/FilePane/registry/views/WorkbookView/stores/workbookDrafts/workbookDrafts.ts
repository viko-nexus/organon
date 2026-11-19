import { create } from "zustand";
import type { CellInput } from "../../utils/parseInput";
import type { WorkbookEdits } from "../../utils/saveWorkbook";

export interface CellRef {
	sheet: string;
	address: string;
	row: number;
	col: number;
}

export interface CellChange extends CellRef {
	/** The draft value before the change; undefined means the file's value. */
	before?: CellInput;
	after?: CellInput;
}

export interface DraftState {
	/** The file revision the edits were made on. */
	revision: string;
	edits: WorkbookEdits;
	undo: CellChange[];
	redo: CellChange[];
}

export function emptyDraft(revision: string): DraftState {
	return { revision, edits: new Map(), undo: [], redo: [] };
}

function withCell(
	edits: WorkbookEdits,
	ref: CellRef,
	input: CellInput | undefined,
): WorkbookEdits {
	const next = new Map(edits);
	const cells = new Map(next.get(ref.sheet));
	if (input) cells.set(ref.address, input);
	else cells.delete(ref.address);
	if (cells.size > 0) next.set(ref.sheet, cells);
	else next.delete(ref.sheet);
	return next;
}

export function applyChange(
	state: DraftState,
	change: CellRef & { after: CellInput },
): DraftState {
	const before = state.edits.get(change.sheet)?.get(change.address);
	return {
		...state,
		edits: withCell(state.edits, change, change.after),
		undo: [...state.undo, { ...change, before }],
		redo: [],
	};
}

export function undoChange(
	state: DraftState,
): { state: DraftState; change: CellChange } | null {
	const change = state.undo.at(-1);
	if (!change) return null;
	return {
		change,
		state: {
			...state,
			edits: withCell(state.edits, change, change.before),
			undo: state.undo.slice(0, -1),
			redo: [...state.redo, change],
		},
	};
}

export function redoChange(
	state: DraftState,
): { state: DraftState; change: CellChange } | null {
	const change = state.redo.at(-1);
	if (!change) return null;
	return {
		change,
		state: {
			...state,
			edits: withCell(state.edits, change, change.after),
			undo: [...state.undo, change],
			redo: state.redo.slice(0, -1),
		},
	};
}

export function countEdits(state: DraftState | undefined): number {
	let total = 0;
	for (const cells of state?.edits.values() ?? []) total += cells.size;
	return total;
}

/**
 * Unsaved workbook edits by document, kept in memory so closing a tab does
 * not lose them. Cleared on save or discard; gone when the app quits.
 */
export const useWorkbookDraftsStore = create<{
	drafts: Record<string, DraftState>;
	setDraft: (key: string, state: DraftState | undefined) => void;
}>((set) => ({
	drafts: {},
	setDraft: (key, state) =>
		set(({ drafts }) => {
			const next = { ...drafts };
			if (state) next[key] = state;
			else delete next[key];
			return { drafts: next };
		}),
}));
