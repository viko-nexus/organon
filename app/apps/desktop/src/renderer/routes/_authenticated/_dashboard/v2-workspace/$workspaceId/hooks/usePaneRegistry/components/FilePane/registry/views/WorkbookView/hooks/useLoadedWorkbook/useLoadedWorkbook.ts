import type ExcelJS from "exceljs";
import { useEffect, useState } from "react";
import {
	type EditBlocker,
	findEditBlockers,
} from "../../utils/findEditBlockers";
import { listWorkbookParts } from "../../utils/listWorkbookParts";
import { normalizeWorkbookPackage } from "../../utils/normalizeWorkbookPackage";
import { parseThemePalette, type ThemePalette } from "../../utils/resolveColor";

export interface LoadedWorkbook {
	workbook: ExcelJS.Workbook;
	palette: ThemePalette;
	blockers: EditBlocker[];
	sheetNames: string[];
}

export type LoadState =
	| { status: "loading" }
	| { status: "error"; message: string }
	| { status: "ready"; value: LoadedWorkbook };

/** Parses the file with ExcelJS, which is loaded only when a workbook opens. */
export function useLoadedWorkbook(bytes: Uint8Array | null): LoadState {
	const [state, setState] = useState<{ bytes: Uint8Array; state: LoadState }>();

	useEffect(() => {
		if (!bytes) return;
		let cancelled = false;
		void (async () => {
			try {
				const { default: ExcelJS } = await import("exceljs");
				const workbook = new ExcelJS.Workbook();
				await workbook.xlsx.load(
					normalizeWorkbookPackage(bytes) as unknown as ArrayBuffer,
				);
				const parts = listWorkbookParts(bytes);
				const themes = (
					workbook as unknown as { _themes?: Record<string, string> }
				)._themes;
				const value: LoadedWorkbook = {
					workbook,
					palette: parseThemePalette(themes?.theme1),
					blockers: findEditBlockers(parts.paths, parts.readText),
					sheetNames: workbook.worksheets
						.filter((sheet) => sheet.state !== "veryHidden")
						.map((sheet) => sheet.name),
				};
				if (!cancelled) setState({ bytes, state: { status: "ready", value } });
			} catch (error) {
				if (cancelled) return;
				setState({
					bytes,
					state: {
						status: "error",
						message: error instanceof Error ? error.message : String(error),
					},
				});
			}
		})();
		return () => {
			cancelled = true;
		};
	}, [bytes]);

	return state && state.bytes === bytes ? state.state : { status: "loading" };
}
