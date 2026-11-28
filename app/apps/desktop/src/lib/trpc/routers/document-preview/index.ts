import { execFile } from "node:child_process";
import { open, stat } from "node:fs/promises";
import nodePath from "node:path";
import { promisify } from "node:util";
import { TRPCError } from "@trpc/server";
import { app, type BrowserWindow, shell } from "electron";
import { ORGANON_HOME_DIR } from "main/lib/app-environment";
import { backupFile } from "main/lib/document-preview/backup-file";
import {
	ConverterMissingError,
	DocumentPdfConverter,
	InputTooLargeError,
} from "main/lib/document-preview/document-pdf-converter";
import {
	findSoffice,
	libreOfficeOpenArgs,
} from "main/lib/document-preview/find-soffice";
import {
	isDelimitedTextFile,
	isOfficeDocumentFile,
	isSafeToOpenExternally,
	isSpreadsheetFile,
} from "shared/file-types";
import { z } from "zod";
import { publicProcedure, router } from "../..";
import { pathIsMissing } from "../external/helpers";

const execFileAsync = promisify(execFile);

const converter = new DocumentPdfConverter({
	cacheDir: nodePath.join(ORGANON_HOME_DIR, "document-preview"),
	findSoffice: () => findSoffice(),
});

const pathInput = z.object({ path: z.string() });

/** Enough for a PDF or a photo. */
const READ_FILE_MAX_BYTES = 20 * 1024 * 1024;

async function existingAbsolutePath(path: string): Promise<string> {
	if (!nodePath.isAbsolute(path)) {
		throw new TRPCError({
			code: "BAD_REQUEST",
			message: "Document preview needs an absolute path.",
		});
	}
	if (await pathIsMissing(path)) {
		throw new TRPCError({
			code: "NOT_FOUND",
			message: "This file no longer exists.",
		});
	}
	return path;
}

/** Shows office documents: as PDF through LibreOffice, or in Quick Look. */
export const createDocumentPreviewRouter = (
	getWindow: () => BrowserWindow | null,
) => {
	return router({
		status: publicProcedure.query(() => ({
			converterAvailable: converter.isAvailable(),
		})),

		toPdf: publicProcedure
			.input(pathInput.extend({ revision: z.string().optional() }))
			.query(async ({ input }) => {
				const path = await existingAbsolutePath(input.path);
				if (
					!isOfficeDocumentFile(path) &&
					!isSpreadsheetFile(path) &&
					!isDelimitedTextFile(path)
				) {
					throw new TRPCError({
						code: "BAD_REQUEST",
						message: "This file type is not converted to PDF.",
					});
				}
				try {
					const pdf = await converter.toPdf(path);
					return { pdf: pdf.toString("base64") };
				} catch (error) {
					throw new TRPCError({
						code:
							error instanceof ConverterMissingError
								? "PRECONDITION_FAILED"
								: error instanceof InputTooLargeError
									? "PAYLOAD_TOO_LARGE"
									: "INTERNAL_SERVER_ERROR",
						message: error instanceof Error ? error.message : String(error),
						cause: error,
					});
				}
			}),

		/** A file's first bytes, for the laptop panel's viewer: any file the user picks. */
		readFile: publicProcedure
			.input(
				pathInput.extend({
					maxBytes: z.number().int().positive().max(READ_FILE_MAX_BYTES),
				}),
			)
			.query(async ({ input }) => {
				const path = await existingAbsolutePath(input.path);
				// Before the open: opening a FIFO waits for a writer.
				if (!(await stat(path)).isFile()) {
					throw new TRPCError({
						code: "BAD_REQUEST",
						message: "Only a file can be shown.",
					});
				}
				const handle = await open(path, "r");
				try {
					const { size } = await handle.stat();
					const buffer = Buffer.alloc(Math.min(size, input.maxBytes));
					const { bytesRead } = await handle.read(buffer, 0, buffer.length, 0);
					return {
						content: buffer.subarray(0, bytesRead).toString("base64"),
						size,
						truncated: size > bytesRead,
					};
				} finally {
					await handle.close();
				}
			}),

		quickLook: publicProcedure.input(pathInput).mutation(async ({ input }) => {
			const path = await existingAbsolutePath(input.path);
			const window = getWindow();
			if (!window) {
				throw new TRPCError({
					code: "PRECONDITION_FAILED",
					message: "No window to show Quick Look in.",
				});
			}
			// The panel takes its item from the key window; from an inactive
			// window it opens empty ("No items selected").
			if (!window.isFocused()) {
				app.focus({ steal: true });
				window.focus();
			}
			window.previewFile(path, nodePath.basename(path));
		}),

		/** Copies a workbook aside before Organon saves over it. */
		backupFile: publicProcedure.input(pathInput).mutation(async ({ input }) => {
			const path = await existingAbsolutePath(input.path);
			if (!isSpreadsheetFile(path)) {
				throw new TRPCError({
					code: "BAD_REQUEST",
					message: "Only workbooks are backed up.",
				});
			}
			return {
				backup: await backupFile({
					path,
					backupDir: nodePath.join(ORGANON_HOME_DIR, "document-backups"),
				}),
			};
		}),

		/** Opens a document in LibreOffice to edit it; the preview follows the saved file. */
		openInLibreOffice: publicProcedure
			.input(pathInput)
			.mutation(async ({ input }) => {
				const path = await existingAbsolutePath(input.path);
				if (
					!isOfficeDocumentFile(path) &&
					!isSpreadsheetFile(path) &&
					!isDelimitedTextFile(path)
				) {
					throw new TRPCError({
						code: "BAD_REQUEST",
						message: "Only office documents open in LibreOffice.",
					});
				}
				const soffice = findSoffice();
				if (!soffice) {
					throw new TRPCError({
						code: "PRECONDITION_FAILED",
						message: "LibreOffice is not installed.",
					});
				}
				await execFileAsync("open", libreOfficeOpenArgs(soffice, path));
			}),

		openWithDefaultApp: publicProcedure
			.input(pathInput)
			.mutation(async ({ input }) => {
				const path = await existingAbsolutePath(input.path);
				// The renderer must not be able to launch programs or scripts.
				if (!isSafeToOpenExternally(path)) {
					throw new TRPCError({
						code: "FORBIDDEN",
						message: "Only documents and media open in their default app.",
					});
				}
				const errorMessage = await shell.openPath(path);
				if (errorMessage) {
					throw new TRPCError({
						code: "INTERNAL_SERVER_ERROR",
						message: errorMessage,
					});
				}
			}),
	});
};
