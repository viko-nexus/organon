import type { MessageDescriptor } from "@lingui/core";
import { msg } from "@lingui/core/macro";
import { Trans, useLingui } from "@lingui/react/macro";
import { Button } from "@organon/ui/button";
import { useCallback, useEffect, useMemo, useState } from "react";
import { DocumentFallback } from "../../../components/DocumentFallback";
import { LoadingState } from "../../../components/LoadingState";
import type { ViewProps } from "../../types";
import { SpreadsheetView } from "../SpreadsheetView/SpreadsheetView";
import { FormulaBar } from "./components/FormulaBar";
import { SheetGrid } from "./components/SheetGrid";
import { WorkbookFooter } from "./components/WorkbookFooter";
import { useLoadedWorkbook } from "./hooks/useLoadedWorkbook";
import { useWorkbookEditor } from "./hooks/useWorkbookEditor";
import { buildSheetGrid, type GridCell } from "./utils/buildSheetGrid";
import type { EditBlocker } from "./utils/findEditBlockers";
import {
	type CellPosition,
	type MoveDirection,
	moveSelection,
} from "./utils/moveSelection";

const BLOCKER_LABELS: Record<EditBlocker, MessageDescriptor> = {
	macros: msg({ message: "macros" }),
	charts: msg({ message: "charts" }),
	"pivot-tables": msg({ message: "pivot tables" }),
	"external-links": msg({ message: "links to other workbooks" }),
	slicers: msg({ message: "slicers" }),
	shapes: msg({ message: "shapes or form controls" }),
	tables: msg({ message: "tables" }),
	"threaded-comments": msg({ message: "threaded comments" }),
};

function Banner({ children }: { children: React.ReactNode }) {
	return (
		<div className="flex shrink-0 flex-wrap items-center gap-2 border-b border-border bg-muted/40 px-3 py-1.5 text-xs text-muted-foreground">
			{children}
		</div>
	);
}

/** xlsx and xlsm, drawn and edited like Excel. */
export function WorkbookView(props: ViewProps) {
	const { document, filePath, workspaceId } = props;
	const { i18n } = useLingui();
	const bytes =
		document.content.kind === "bytes" ? document.content.value : null;
	const revision =
		document.content.kind === "bytes" ? document.content.revision : "";
	const load = useLoadedWorkbook(bytes);
	const loaded = load.status === "ready" ? load.value : null;
	const [activeSheet, setActiveSheet] = useState<{
		filePath: string;
		name: string;
	}>();
	const sheetName =
		activeSheet?.filePath === filePath &&
		loaded?.sheetNames.includes(activeSheet.name)
			? activeSheet.name
			: loaded?.sheetNames[0];
	const grid = useMemo(() => {
		const sheet = sheetName
			? loaded?.workbook.getWorksheet(sheetName)
			: undefined;
		return loaded && sheet
			? buildSheetGrid(sheet, loaded.workbook, loaded.palette)
			: null;
	}, [loaded, sheetName]);
	const editor = useWorkbookEditor({
		workspaceId,
		filePath,
		bytes,
		revision,
		loaded,
		reload: () => void document.reload(),
	});
	const readOnly = !loaded || loaded.blockers.length > 0;
	const [selection, setSelection] = useState<CellPosition>({ row: 1, col: 1 });
	const [editing, setEditing] = useState<string | null>(null);

	// biome-ignore lint/correctness/useExhaustiveDependencies: reset on a new sheet or file
	useEffect(() => {
		setSelection({ row: 1, col: 1 });
		setEditing(null);
	}, [sheetName, filePath]);

	const editorDisplay = editor.display;
	const display = useCallback(
		(cell: GridCell) => editorDisplay(sheetName ?? "", cell),
		[editorDisplay, sheetName],
	);
	const selectedCell = grid?.rows[selection.row - 1]?.cells[selection.col - 1];
	const selectedShown = selectedCell ? display(selectedCell) : null;

	const commitText = (text: string) => {
		if (!selectedCell || !sheetName || readOnly) return;
		if (text === selectedShown?.input) return;
		editor.commit(
			{
				sheet: sheetName,
				address: selectedCell.address,
				row: selectedCell.row,
				col: selectedCell.col,
			},
			text,
		);
	};

	const commit = (move: MoveDirection) => {
		if (editing === null) return;
		commitText(editing);
		setEditing(null);
		if (grid && move !== "none") {
			setSelection(moveSelection(grid, selection, move));
		}
	};

	if (load.status === "loading" || (load.status === "ready" && !grid)) {
		return <LoadingState />;
	}
	// ExcelJS cannot read every workbook; SheetJS still shows it read-only.
	if (load.status === "error") {
		const reason = load.message;
		return (
			<div className="flex h-full w-full flex-col">
				<Banner>
					<Trans>
						Editing is off: this workbook could not be opened for editing, so it
						is shown read-only. ({reason})
					</Trans>
				</Banner>
				<div className="min-h-0 flex-1">
					<SpreadsheetView {...props} />
				</div>
			</div>
		);
	}
	if (!grid || !loaded || !sheetName) {
		return (
			<DocumentFallback
				filePath={filePath}
				message={<Trans>This workbook could not be read.</Trans>}
			/>
		);
	}

	const blockerList = loaded.blockers
		.map((blocker) => i18n._(BLOCKER_LABELS[blocker]))
		.join(", ");

	return (
		<div className="flex h-full w-full flex-col">
			{loaded.blockers.length > 0 && (
				<Banner>
					<Trans>
						Editing is off: this workbook has {blockerList}, which saving here
						could lose. Edit it in its default app.
					</Trans>
				</Banner>
			)}
			{editor.conflict && (
				<Banner>
					<Trans>This file changed on disk while you were editing it.</Trans>
					<Button
						size="xs"
						variant="outline"
						onClick={() => void editor.save(true)}
					>
						<Trans>Overwrite</Trans>
					</Button>
					<Button size="xs" variant="outline" onClick={editor.discard}>
						<Trans>Discard My Edits</Trans>
					</Button>
				</Banner>
			)}
			{editor.staleDraft && !editor.conflict && (
				<Banner>
					<Trans>
						This file changed on disk. Saving applies your unsaved edits to the
						new version.
					</Trans>
					<Button size="xs" variant="outline" onClick={editor.discard}>
						<Trans>Discard My Edits</Trans>
					</Button>
				</Banner>
			)}
			{grid.truncated && (
				<Banner>
					<Trans>Only the first 1,000 rows and 100 columns are shown.</Trans>
				</Banner>
			)}
			<FormulaBar
				address={selectedCell?.address ?? ""}
				value={editing ?? selectedShown?.input ?? ""}
				editing={editing !== null}
				readOnly={readOnly}
				onFocus={() => setEditing(selectedShown?.input ?? "")}
				onChange={setEditing}
				onCommit={() => commit("none")}
				onCancel={() => setEditing(null)}
			/>
			<div className="min-h-0 flex-1">
				<SheetGrid
					grid={grid}
					display={display}
					selection={selection}
					editing={editing}
					readOnly={readOnly}
					onSelect={setSelection}
					onStartEdit={setEditing}
					onEditChange={setEditing}
					onCommit={commit}
					onCancel={() => setEditing(null)}
					onClear={() => commitText("")}
					onUndo={editor.undo}
					onRedo={editor.redo}
					onSave={() => void editor.save()}
					onPaste={(text) => commitText(text.replace(/\r?\n$/, ""))}
				/>
			</div>
			<WorkbookFooter
				filePath={filePath}
				sheetNames={loaded.sheetNames}
				activeSheet={sheetName}
				onSelectSheet={(name) => setActiveSheet({ filePath, name })}
				editCount={editor.editCount}
				saving={editor.saving}
				onSave={() => void editor.save()}
			/>
		</div>
	);
}
