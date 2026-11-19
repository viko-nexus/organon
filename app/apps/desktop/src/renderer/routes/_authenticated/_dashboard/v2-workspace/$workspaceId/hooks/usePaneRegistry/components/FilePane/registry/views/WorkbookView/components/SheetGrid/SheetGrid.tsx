import type { CSSProperties, KeyboardEvent } from "react";
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import type {
	GridCell,
	SheetGrid as SheetGridModel,
} from "../../utils/buildSheetGrid";
import type { CellShown } from "../../utils/cellDisplay";
import {
	type CellPosition,
	type MoveDirection,
	moveSelection,
} from "../../utils/moveSelection";

const ROW_HEADER_WIDTH = 44;
const HEADER_HEIGHT = 20;
const GRIDLINE = "1px solid #E1E1E1";
const SELECTED = "#217346";

const ALIGN_BY_KIND: Record<CellShown["kind"], CSSProperties["textAlign"]> = {
	number: "right",
	date: "right",
	boolean: "center",
	error: "center",
	string: "left",
	empty: "left",
};

interface SheetGridProps {
	grid: SheetGridModel;
	display: (cell: GridCell) => CellShown;
	selection: CellPosition;
	editing: string | null;
	readOnly: boolean;
	onSelect: (position: CellPosition) => void;
	onStartEdit: (text: string) => void;
	onEditChange: (text: string) => void;
	onCommit: (move: MoveDirection) => void;
	onCancel: () => void;
	onClear: () => void;
	onUndo: () => void;
	onRedo: () => void;
	onSave: () => void;
	onPaste: (text: string) => void;
}

export function SheetGrid({
	grid,
	display,
	selection,
	editing,
	readOnly,
	onSelect,
	onStartEdit,
	onEditChange,
	onCommit,
	onCancel,
	onClear,
	onUndo,
	onRedo,
	onSave,
	onPaste,
}: SheetGridProps) {
	const containerRef = useRef<HTMLDivElement>(null);
	const editorRef = useRef<HTMLInputElement>(null);
	const [imageUrls, setImageUrls] = useState<Record<string, string>>({});
	const visibleColumns = useMemo(
		() => grid.columns.filter((column) => !column.hidden),
		[grid.columns],
	);
	const tableWidth =
		ROW_HEADER_WIDTH +
		visibleColumns.reduce((total, column) => total + column.width, 0);

	useEffect(() => {
		const urls: Record<string, string> = {};
		for (const image of grid.images) {
			urls[image.key] = URL.createObjectURL(
				new Blob([image.data as BlobPart], {
					type: `image/${image.extension}`,
				}),
			);
		}
		setImageUrls(urls);
		return () => {
			for (const url of Object.values(urls)) URL.revokeObjectURL(url);
		};
	}, [grid.images]);

	useLayoutEffect(() => {
		if (editing === null) {
			containerRef.current?.focus({ preventScroll: true });
		} else {
			editorRef.current?.focus();
		}
	}, [editing]);

	useLayoutEffect(() => {
		containerRef.current
			?.querySelector(`[data-cell="${selection.row}:${selection.col}"]`)
			?.scrollIntoView({ block: "nearest", inline: "nearest" });
	}, [selection]);

	const selectedCell = grid.rows[selection.row - 1]?.cells[selection.col - 1];

	const handleKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
		if (editing !== null) return;
		const meta = event.metaKey || event.ctrlKey;
		const key = event.key;
		const move = (direction: MoveDirection) => {
			event.preventDefault();
			onSelect(moveSelection(grid, selection, direction));
		};
		if (meta && key.toLowerCase() === "s") {
			event.preventDefault();
			event.stopPropagation();
			onSave();
		} else if (meta && key.toLowerCase() === "z") {
			event.preventDefault();
			if (event.shiftKey) onRedo();
			else onUndo();
		} else if (meta && key.toLowerCase() === "y") {
			event.preventDefault();
			onRedo();
		} else if (meta && key.toLowerCase() === "c" && selectedCell) {
			event.preventDefault();
			void navigator.clipboard.writeText(display(selectedCell).text);
		} else if (meta && key.toLowerCase() === "v" && !readOnly) {
			event.preventDefault();
			void navigator.clipboard.readText().then(onPaste);
		} else if (key === "ArrowDown") move("down");
		else if (key === "ArrowUp") move("up");
		else if (key === "ArrowRight") move("right");
		else if (key === "ArrowLeft") move("left");
		else if (key === "Tab") move(event.shiftKey ? "left" : "right");
		else if (key === "Enter") move(event.shiftKey ? "up" : "down");
		else if (readOnly || meta || event.altKey) return;
		else if (key === "F2" && selectedCell) {
			event.preventDefault();
			onStartEdit(display(selectedCell).input);
		} else if (key === "Delete" || key === "Backspace") {
			event.preventDefault();
			onClear();
		} else if (key.length === 1) {
			event.preventDefault();
			onStartEdit(key);
		}
	};

	const handleEditorKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
		if (event.key === "Enter") {
			event.preventDefault();
			onCommit(event.shiftKey ? "up" : "down");
		} else if (event.key === "Tab") {
			event.preventDefault();
			onCommit(event.shiftKey ? "left" : "right");
		} else if (event.key === "Escape") {
			event.preventDefault();
			event.stopPropagation();
			onCancel();
		}
	};

	return (
		// biome-ignore lint/a11y/useSemanticElements: the scroll container holds the table and its pictures
		<div
			ref={containerRef}
			role="grid"
			aria-label={grid.name}
			tabIndex={0}
			onKeyDown={handleKeyDown}
			className="relative h-full w-full overflow-auto bg-white text-black outline-none select-none"
		>
			<div className="relative" style={{ width: tableWidth }}>
				<table
					className="border-collapse"
					style={{
						tableLayout: "fixed",
						width: tableWidth,
						fontFamily: 'Calibri, "Aptos Narrow", Arial, sans-serif',
						fontSize: "11pt",
					}}
				>
					<colgroup>
						<col style={{ width: ROW_HEADER_WIDTH }} />
						{visibleColumns.map((column) => (
							<col key={column.name} style={{ width: column.width }} />
						))}
					</colgroup>
					<thead>
						<tr style={{ height: HEADER_HEIGHT }}>
							<th className="sticky top-0 left-0 z-30 border border-[#D4D4D4] bg-[#F3F3F3]" />
							{visibleColumns.map((column) => (
								<th
									key={column.name}
									className="sticky top-0 z-20 border border-[#D4D4D4] text-center text-[11px] font-normal"
									style={{
										backgroundColor:
											column.index === selection.col ? "#D3F0E0" : "#F3F3F3",
										color:
											column.index === selection.col ? SELECTED : "#616161",
									}}
								>
									{column.name}
								</th>
							))}
						</tr>
					</thead>
					<tbody>
						{grid.rows.map((row) =>
							row.hidden ? null : (
								<tr key={row.number} style={{ height: row.height }}>
									<th
										className="sticky left-0 z-10 border border-[#D4D4D4] px-1 text-right text-[11px] font-normal"
										style={{
											backgroundColor:
												row.number === selection.row ? "#D3F0E0" : "#F3F3F3",
											color:
												row.number === selection.row ? SELECTED : "#616161",
										}}
									>
										{row.number}
									</th>
									{row.cells.map((cell) => {
										if (cell.covered || grid.columns[cell.col - 1]?.hidden) {
											return null;
										}
										const shown = display(cell);
										const selected =
											cell.row === selection.row && cell.col === selection.col;
										const textAlign = cell.alignFromValue
											? ALIGN_BY_KIND[shown.kind]
											: cell.style.textAlign;
										// Text runs on into an empty cell to its right, as in Excel.
										const next = row.cells[cell.col + cell.colSpan - 1];
										const overflows =
											shown.kind === "string" &&
											textAlign === "left" &&
											cell.style.whiteSpace !== "pre-wrap" &&
											next !== undefined &&
											!next.covered &&
											display(next).text === "";
										const style: CSSProperties = {
											border: GRIDLINE,
											...cell.style,
											textAlign,
											overflow: overflows ? "visible" : "hidden",
											textOverflow: overflows ? "clip" : "ellipsis",
											...(selected
												? {
														outline: `2px solid ${SELECTED}`,
														outlineOffset: -2,
														position: "relative",
														zIndex: 5,
													}
												: {}),
										};
										return (
											<td
												key={cell.address}
												data-cell={`${cell.row}:${cell.col}`}
												colSpan={cell.colSpan}
												rowSpan={cell.rowSpan}
												title={shown.text.length > 12 ? shown.text : undefined}
												style={style}
												className="px-[3px] leading-tight whitespace-nowrap"
												onMouseDown={(event) => {
													if (event.button !== 0) return;
													if (editing !== null) onCommit("none");
													onSelect({ row: cell.row, col: cell.col });
												}}
												onDoubleClick={() => {
													if (!readOnly) onStartEdit(shown.input);
												}}
											>
												{selected && editing !== null ? (
													<input
														ref={editorRef}
														value={editing}
														onChange={(event) =>
															onEditChange(event.target.value)
														}
														onKeyDown={handleEditorKeyDown}
														onBlur={() => onCommit("none")}
														className="absolute inset-0 h-full w-full border-0 bg-white px-[3px] text-black outline-none"
														style={{
															font: "inherit",
															textAlign: "left",
															minWidth: 120,
														}}
													/>
												) : shown.fill ? (
													<span className="flex justify-between gap-1">
														<span>{shown.fill[0]}</span>
														<span>{shown.fill[1]}</span>
													</span>
												) : (
													shown.text
												)}
											</td>
										);
									})}
								</tr>
							),
						)}
					</tbody>
				</table>
				{grid.images.map((image) =>
					imageUrls[image.key] ? (
						<img
							key={image.key}
							src={imageUrls[image.key]}
							alt=""
							className="pointer-events-none absolute"
							style={{
								left: ROW_HEADER_WIDTH + image.left,
								top: HEADER_HEIGHT + image.top,
								width: image.width,
								height: image.height,
							}}
						/>
					) : null,
				)}
			</div>
		</div>
	);
}
