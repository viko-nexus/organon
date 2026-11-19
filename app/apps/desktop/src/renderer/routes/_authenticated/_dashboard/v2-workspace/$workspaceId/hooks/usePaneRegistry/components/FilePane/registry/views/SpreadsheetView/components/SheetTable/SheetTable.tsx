import { Trans } from "@lingui/react/macro";
import { cn } from "@organon/ui/utils";
import type { SheetModel } from "../../utils/readWorkbook";

const ROW_HEADER_WIDTH = 44;

const HEADER_CELL =
	"sticky bg-muted px-1 font-normal text-muted-foreground border-b border-r border-border";

export function SheetTable({ sheet }: { sheet: SheetModel }) {
	if (sheet.rows.length === 0) {
		return (
			<div className="p-4 text-sm text-muted-foreground">
				<Trans>This sheet is empty.</Trans>
			</div>
		);
	}

	const tableWidth =
		ROW_HEADER_WIDTH +
		sheet.columns.reduce((total, column) => total + column.width, 0);

	return (
		<table
			className="border-separate border-spacing-0 text-xs"
			style={{ tableLayout: "fixed", width: tableWidth }}
		>
			<colgroup>
				<col style={{ width: ROW_HEADER_WIDTH }} />
				{sheet.columns.map((column) => (
					<col key={column.name} style={{ width: column.width }} />
				))}
			</colgroup>
			<thead>
				<tr>
					<th className={cn(HEADER_CELL, "top-0 left-0 z-20")} />
					{sheet.columns.map((column) => (
						<th key={column.name} className={cn(HEADER_CELL, "top-0 z-10")}>
							{column.name}
						</th>
					))}
				</tr>
			</thead>
			<tbody>
				{sheet.rows.map((row) => (
					<tr key={row.number}>
						<th className={cn(HEADER_CELL, "left-0 z-10 text-right")}>
							{row.number}
						</th>
						{row.cells.map((cell) =>
							cell.covered ? null : (
								<td
									key={cell.address}
									colSpan={cell.colSpan}
									rowSpan={cell.rowSpan}
									title={cell.text || undefined}
									className={cn(
										"overflow-hidden text-ellipsis whitespace-nowrap border-b border-r border-border/60 px-1.5 py-0.5 select-text",
										cell.numeric && "text-right tabular-nums",
									)}
								>
									{cell.text}
								</td>
							),
						)}
					</tr>
				))}
			</tbody>
		</table>
	);
}
