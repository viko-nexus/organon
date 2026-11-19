import { Trans } from "@lingui/react/macro";
import { formatNumber } from "@organon/i18n/format";
import { getFileExtension } from "@organon/shared/media-files";
import { cn } from "@organon/ui/utils";
import { useMemo, useState } from "react";
import { DocumentActions } from "../../../components/DocumentActions";
import { DocumentFallback } from "../../../components/DocumentFallback";
import type { ViewProps } from "../../types";
import { SheetTable } from "./components/SheetTable";
import { readWorkbook, type SheetModel } from "./utils/readWorkbook";

const MAX_ROWS = 1000;
const MAX_COLUMNS = 100;

type Parsed = { sheets: SheetModel[] } | { error: string };

export function SpreadsheetView({ document, filePath }: ViewProps) {
	const content =
		document.content.kind === "bytes" || document.content.kind === "text"
			? document.content.value
			: null;
	const delimiter = getFileExtension(filePath) === "tsv" ? "\t" : undefined;
	const parsed = useMemo<Parsed | null>(() => {
		if (content === null) return null;
		try {
			return {
				sheets: readWorkbook(content, {
					maxRows: MAX_ROWS,
					maxColumns: MAX_COLUMNS,
					delimiter,
				}),
			};
		} catch (error) {
			return { error: error instanceof Error ? error.message : String(error) };
		}
	}, [content, delimiter]);
	// The pane reuses this view when another workbook opens in it.
	const [active, setActive] = useState<{ filePath: string; name: string }>();
	const activeName = active?.filePath === filePath ? active.name : null;

	if (!parsed) return null;
	if ("error" in parsed) {
		return (
			<DocumentFallback
				filePath={filePath}
				message={<Trans>This spreadsheet could not be read.</Trans>}
				detail={parsed.error}
			/>
		);
	}

	const { sheets } = parsed;
	const sheet =
		sheets.find((candidate) => candidate.name === activeName) ?? sheets[0];
	if (!sheet) {
		return (
			<DocumentFallback
				filePath={filePath}
				message={<Trans>This workbook has no sheets.</Trans>}
			/>
		);
	}
	const truncated =
		sheet.rowCount > sheet.rows.length ||
		sheet.columnCount > sheet.columns.length;
	const shownRows = formatNumber(sheet.rows.length);
	const rowCount = formatNumber(sheet.rowCount);
	const shownColumns = formatNumber(sheet.columns.length);
	const columnCount = formatNumber(sheet.columnCount);

	return (
		<div className="flex h-full w-full flex-col">
			{truncated && (
				<div className="border-b border-border px-3 py-1 text-xs text-muted-foreground">
					<Trans>
						Showing {shownRows} of {rowCount} rows and {shownColumns} of{" "}
						{columnCount} columns.
					</Trans>
				</div>
			)}
			<div className="min-h-0 flex-1 overflow-auto">
				<SheetTable key={sheet.name} sheet={sheet} />
			</div>
			<div className="flex items-center gap-2 border-t border-border px-2 py-1">
				<div className="flex min-w-0 flex-1 gap-1 overflow-x-auto">
					{sheets.map((candidate) => (
						<button
							key={candidate.name}
							type="button"
							onClick={() => setActive({ filePath, name: candidate.name })}
							className={cn(
								"shrink-0 rounded px-2 py-0.5 text-xs text-muted-foreground hover:bg-accent/60",
								candidate === sheet && "bg-accent text-accent-foreground",
							)}
						>
							{candidate.name}
						</button>
					))}
				</div>
				<DocumentActions filePath={filePath} compact />
			</div>
		</div>
	);
}
