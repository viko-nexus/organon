import { describe, expect, it } from "bun:test";
import {
	applyChange,
	type DraftState,
	emptyDraft,
	redoChange,
	undoChange,
} from "./workbookDrafts";

const cell = { sheet: "BoQ", address: "C3", row: 3, col: 3 };

describe("workbook drafts", () => {
	it("records an edit and undoes it back to the file's value", () => {
		let state: DraftState = emptyDraft("rev-1");
		state = applyChange(state, {
			...cell,
			after: { kind: "number", value: 7000 },
		});
		expect(state.edits.get("BoQ")?.get("C3")).toEqual({
			kind: "number",
			value: 7000,
		});

		const undone = undoChange(state);
		expect(undone?.change).toMatchObject({ ...cell, before: undefined });
		expect(undone?.state.edits.get("BoQ")?.has("C3") ?? false).toBe(false);
		expect(undone?.state.redo).toHaveLength(1);
	});

	it("undoes a second edit of a cell to the first edit, and redoes it", () => {
		let state = emptyDraft("rev-1");
		state = applyChange(state, {
			...cell,
			after: { kind: "number", value: 1 },
		});
		state = applyChange(state, {
			...cell,
			after: { kind: "number", value: 2 },
		});

		const undone = undoChange(state);
		expect(undone?.state.edits.get("BoQ")?.get("C3")).toEqual({
			kind: "number",
			value: 1,
		});
		const redone = redoChange(undone?.state ?? state);
		expect(redone?.state.edits.get("BoQ")?.get("C3")).toEqual({
			kind: "number",
			value: 2,
		});
	});

	it("drops the redo history when a new edit is made", () => {
		let state = emptyDraft("rev-1");
		state = applyChange(state, {
			...cell,
			after: { kind: "number", value: 1 },
		});
		state = undoChange(state)?.state ?? state;
		state = applyChange(state, {
			...cell,
			after: { kind: "text", value: "x" },
		});
		expect(state.redo).toEqual([]);
		expect(redoChange(state)).toBeNull();
		expect(undoChange(emptyDraft("rev-1"))).toBeNull();
	});
});
