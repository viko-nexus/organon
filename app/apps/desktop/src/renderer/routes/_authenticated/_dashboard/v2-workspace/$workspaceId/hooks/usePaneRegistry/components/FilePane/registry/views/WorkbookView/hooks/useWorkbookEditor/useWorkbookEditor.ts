import { useLingui } from "@lingui/react/macro";
import { errorMessage } from "@organon/i18n/errors";
import { toast } from "@organon/ui/sonner";
import { useWorkspaceClient } from "@organon/workspace-client";
import type ExcelJS from "exceljs";
import { useCallback, useEffect, useRef, useState } from "react";
import { electronTrpc } from "renderer/lib/electron-trpc";
import { utils } from "xlsx";
import {
	applyChange,
	type CellChange,
	type CellRef,
	countEdits,
	emptyDraft,
	redoChange,
	undoChange,
	useWorkbookDraftsStore,
} from "../../stores/workbookDrafts";
import { cellInput, type GridCell } from "../../utils/buildSheetGrid";
import { type CellShown, cellDisplay } from "../../utils/cellDisplay";
import { type CellInput, parseInput } from "../../utils/parseInput";
import { toBase64 } from "../../utils/toBase64";
import type {
	CalcSheet,
	WorkbookCalculator,
} from "../../utils/WorkbookCalculator";
import type { LoadedWorkbook } from "../useLoadedWorkbook";

function calcSheets(workbook: ExcelJS.Workbook): CalcSheet[] {
	return workbook.worksheets.map((sheet) => {
		const cells: CalcSheet["cells"] = [];
		sheet.eachRow((row, rowNumber) => {
			row.eachCell((cell, colNumber) => {
				cells.push({
					row: rowNumber,
					col: colNumber,
					formula: cell.formula || undefined,
					value: cell.value,
				});
			});
		});
		return { name: sheet.name, cells };
	});
}

function position(address: string) {
	const { r, c } = utils.decode_cell(address);
	return { row: r + 1, col: c + 1 };
}

/**
 * Edits, recalculation and saving for one workbook. Unsaved edits live in
 * the drafts store by document, so they outlive this view.
 */
export function useWorkbookEditor({
	workspaceId,
	filePath,
	bytes,
	revision,
	loaded,
	reload,
}: {
	workspaceId: string;
	filePath: string;
	bytes: Uint8Array | null;
	revision: string;
	loaded: LoadedWorkbook | null;
	reload: () => void;
}) {
	const { t } = useLingui();
	const draftKey = `${workspaceId}\0${filePath}`;
	const draft = useWorkbookDraftsStore((state) => state.drafts[draftKey]);
	const setDraft = useWorkbookDraftsStore((state) => state.setDraft);
	const { trpcClient } = useWorkspaceClient();
	const backup = electronTrpc.documentPreview.backupFile.useMutation();
	const calculatorRef = useRef<{
		workbook: ExcelJS.Workbook;
		calculator: WorkbookCalculator;
	} | null>(null);
	const [, setCalculatorVersion] = useState(0);
	const [saving, setSaving] = useState(false);
	const [conflict, setConflict] = useState(false);
	const editCount = countEdits(draft);

	const readDraft = useCallback(
		() => useWorkbookDraftsStore.getState().drafts[draftKey],
		[draftKey],
	);

	const fileInput = useCallback(
		(ref: CellRef): CellInput => {
			const cell = loaded?.workbook
				.getWorksheet(ref.sheet)
				?.findCell(ref.row, ref.col);
			return parseInput(cell ? cellInput(cell) : "");
		},
		[loaded],
	);

	const ensureCalculator = useCallback(async () => {
		if (!loaded) return null;
		const current = calculatorRef.current;
		if (current?.workbook === loaded.workbook) return current.calculator;
		const { WorkbookCalculator } = await import(
			"../../utils/WorkbookCalculator"
		);
		const calculator = WorkbookCalculator.fromSheets(
			calcSheets(loaded.workbook),
		);
		for (const [sheet, cells] of readDraft()?.edits ?? []) {
			for (const [address, input] of cells) {
				const { row, col } = position(address);
				calculator.set(sheet, row, col, input);
			}
		}
		calculatorRef.current?.calculator.destroy();
		calculatorRef.current = { workbook: loaded.workbook, calculator };
		setCalculatorVersion((version) => version + 1);
		return calculator;
	}, [loaded, readDraft]);

	useEffect(() => {
		if (editCount > 0) void ensureCalculator();
	}, [editCount, ensureCalculator]);

	useEffect(
		() => () => {
			calculatorRef.current?.calculator.destroy();
			calculatorRef.current = null;
		},
		[],
	);

	const replay = useCallback(
		async (change: CellChange, input: CellInput | undefined) => {
			const calculator = await ensureCalculator();
			calculator?.set(
				change.sheet,
				change.row,
				change.col,
				input ?? fileInput(change),
			);
			setCalculatorVersion((version) => version + 1);
		},
		[ensureCalculator, fileInput],
	);

	const commit = useCallback(
		(ref: CellRef, text: string) => {
			const input = parseInput(text);
			const next = applyChange(readDraft() ?? emptyDraft(revision), {
				...ref,
				after: input,
			});
			setDraft(draftKey, next);
			void replay(ref, input);
		},
		[draftKey, readDraft, replay, revision, setDraft],
	);

	const undo = useCallback(() => {
		const current = readDraft();
		const result = current && undoChange(current);
		if (!result) return;
		setDraft(draftKey, result.state);
		void replay(result.change, result.change.before);
	}, [draftKey, readDraft, replay, setDraft]);

	const redo = useCallback(() => {
		const current = readDraft();
		const result = current && redoChange(current);
		if (!result) return;
		setDraft(draftKey, result.state);
		void replay(result.change, result.change.after);
	}, [draftKey, readDraft, replay, setDraft]);

	const discard = useCallback(() => {
		setDraft(draftKey, undefined);
		calculatorRef.current?.calculator.destroy();
		calculatorRef.current = null;
		setConflict(false);
		setCalculatorVersion((version) => version + 1);
	}, [draftKey, setDraft]);

	const save = useCallback(
		async (force = false) => {
			const current = readDraft();
			if (!bytes || !current || countEdits(current) === 0 || saving) return;
			setSaving(true);
			try {
				const calculator = await ensureCalculator();
				const { saveWorkbook } = await import("../../utils/saveWorkbook");
				const output = await saveWorkbook({
					bytes,
					edits: current.edits,
					resultAt: (sheet, address) => {
						const { row, col } = position(address);
						return calculator?.value(sheet, row, col);
					},
				});
				await backup.mutateAsync({ path: filePath });
				const result = await trpcClient.filesystem.writeFile.mutate({
					workspaceId,
					absolutePath: filePath,
					content: { kind: "base64", data: toBase64(output) },
					precondition: force ? undefined : { ifMatch: revision },
				});
				if (!result.ok) {
					if (result.reason === "conflict") setConflict(true);
					else toast.error(t({ message: "Could not save the workbook" }));
					return;
				}
				setDraft(draftKey, undefined);
				setConflict(false);
				toast.success(t({ message: "Workbook saved" }));
				reload();
			} catch (error) {
				toast.error(
					errorMessage(error, t({ message: "Could not save the workbook" })),
				);
			} finally {
				setSaving(false);
			}
		},
		[
			backup,
			bytes,
			draftKey,
			ensureCalculator,
			filePath,
			readDraft,
			reload,
			revision,
			saving,
			setDraft,
			t,
			trpcClient,
			workspaceId,
		],
	);

	const display = useCallback(
		(sheet: string, cell: GridCell): CellShown => {
			const edit = draft?.edits.get(sheet)?.get(cell.address);
			const current = calculatorRef.current;
			const calculator =
				editCount > 0 && current?.workbook === loaded?.workbook
					? current?.calculator
					: undefined;
			return cellDisplay(
				cell,
				edit,
				calculator
					? () => calculator.value(sheet, cell.row, cell.col)
					: undefined,
			);
		},
		[draft, editCount, loaded],
	);

	return {
		editCount,
		canUndo: (draft?.undo.length ?? 0) > 0,
		canRedo: (draft?.redo.length ?? 0) > 0,
		staleDraft: editCount > 0 && draft?.revision !== revision,
		conflict,
		saving,
		commit,
		undo,
		redo,
		save,
		discard,
		display,
	};
}
