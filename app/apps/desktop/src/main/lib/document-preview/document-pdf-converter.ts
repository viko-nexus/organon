import { execFile } from "node:child_process";
import { createHash } from "node:crypto";
import {
	mkdir,
	readdir,
	readFile,
	rename,
	rm,
	stat,
	utimes,
	writeFile,
} from "node:fs/promises";
import { extname, join } from "node:path";
import { pathToFileURL } from "node:url";
import { promisify } from "node:util";

const execFileAsync = promisify(execFile);

export interface RunSofficeInput {
	sofficePath: string;
	args: string[];
	timeoutMs: number;
}

export type RunSoffice = (input: RunSofficeInput) => Promise<void>;

export class ConverterMissingError extends Error {
	constructor() {
		super("LibreOffice is not installed.");
		this.name = "ConverterMissingError";
	}
}

export class InputTooLargeError extends Error {
	constructor(maxInputBytes: number) {
		super(
			`This file is larger than ${Math.round(maxInputBytes / 1024 / 1024)} MB, too large to convert.`,
		);
		this.name = "InputTooLargeError";
	}
}

export class ConversionFailedError extends Error {
	constructor(message: string) {
		super(message);
		this.name = "ConversionFailedError";
	}
}

const runSofficeProcess: RunSoffice = async ({
	sofficePath,
	args,
	timeoutMs,
}) => {
	await execFileAsync(sofficePath, args, {
		timeout: timeoutMs,
		killSignal: "SIGKILL",
		maxBuffer: 4 * 1024 * 1024,
	});
};

async function exists(path: string): Promise<boolean> {
	try {
		await stat(path);
		return true;
	} catch {
		return false;
	}
}

/**
 * Converts office documents to PDF with LibreOffice, one at a time. PDFs are
 * cached by the document's content, so an unchanged file opens at once.
 */
export class DocumentPdfConverter {
	private readonly cacheDir: string;
	private readonly findSoffice: () => string | null;
	private readonly run: RunSoffice;
	private readonly timeoutMs: number;
	private readonly maxCachedPdfs: number;
	private readonly maxInputBytes: number;
	private queue: Promise<unknown> = Promise.resolve();
	private readonly inFlight = new Map<string, Promise<Buffer>>();

	constructor({
		cacheDir,
		findSoffice,
		run = runSofficeProcess,
		timeoutMs = 120_000,
		maxCachedPdfs = 50,
		maxInputBytes = 200 * 1024 * 1024,
	}: {
		cacheDir: string;
		findSoffice: () => string | null;
		run?: RunSoffice;
		timeoutMs?: number;
		maxCachedPdfs?: number;
		maxInputBytes?: number;
	}) {
		this.cacheDir = cacheDir;
		this.findSoffice = findSoffice;
		this.run = run;
		this.timeoutMs = timeoutMs;
		this.maxCachedPdfs = maxCachedPdfs;
		this.maxInputBytes = maxInputBytes;
	}

	isAvailable(): boolean {
		return this.findSoffice() !== null;
	}

	async toPdf(inputPath: string): Promise<Buffer> {
		const sofficePath = this.findSoffice();
		if (!sofficePath) throw new ConverterMissingError();

		if ((await stat(inputPath)).size > this.maxInputBytes) {
			throw new InputTooLargeError(this.maxInputBytes);
		}
		const content = await readFile(inputPath);
		const key = createHash("sha256").update(content).digest("hex");
		const cachedPdf = join(this.cacheDir, `${key}.pdf`);
		const cached = await this.readCached(cachedPdf);
		if (cached) return cached;

		const pending = this.inFlight.get(key);
		if (pending) return pending;
		const conversion = this.enqueue(() =>
			this.convert({
				sofficePath,
				content,
				extension: extname(inputPath).toLowerCase(),
				key,
				cachedPdf,
			}),
		).finally(() => this.inFlight.delete(key));
		this.inFlight.set(key, conversion);
		return conversion;
	}

	/** A PDF pruned between the check and the read counts as a miss. */
	private async readCached(cachedPdf: string): Promise<Buffer | null> {
		try {
			const now = new Date();
			await utimes(cachedPdf, now, now);
			return await readFile(cachedPdf);
		} catch {
			return null;
		}
	}

	private enqueue<T>(task: () => Promise<T>): Promise<T> {
		const result = this.queue.then(task, task);
		this.queue = result.catch(() => undefined);
		return result;
	}

	private async convert({
		sofficePath,
		content,
		extension,
		key,
		cachedPdf,
	}: {
		sofficePath: string;
		content: Buffer;
		extension: string;
		key: string;
		cachedPdf: string;
	}): Promise<Buffer> {
		const workDir = join(this.cacheDir, `work-${key}`);
		await mkdir(workDir, { recursive: true });
		try {
			const input = join(workDir, `document${extension}`);
			await writeFile(input, content);
			const profile = pathToFileURL(join(this.cacheDir, "profile")).href;
			try {
				await this.run({
					sofficePath,
					timeoutMs: this.timeoutMs,
					args: [
						`-env:UserInstallation=${profile}`,
						"--headless",
						"--norestore",
						"--convert-to",
						"pdf",
						"--outdir",
						workDir,
						input,
					],
				});
			} catch (error) {
				throw new ConversionFailedError(
					`LibreOffice could not convert the file: ${error instanceof Error ? error.message : String(error)}`,
				);
			}
			const output = join(workDir, "document.pdf");
			if (!(await exists(output))) {
				throw new ConversionFailedError("LibreOffice wrote no PDF.");
			}
			await rename(output, cachedPdf);
		} finally {
			await rm(workDir, { recursive: true, force: true });
		}
		await this.prune();
		return readFile(cachedPdf);
	}

	/**
	 * Runs inside the queue, so no conversion is using a work folder: any
	 * left are from a quit or crash mid-conversion.
	 */
	private async prune(): Promise<void> {
		const names = await readdir(this.cacheDir);
		await Promise.all(
			names
				.filter((name) => name.startsWith("work-"))
				.map((name) =>
					rm(join(this.cacheDir, name), { recursive: true, force: true }),
				),
		);
		const pdfs = names.filter((name) => name.endsWith(".pdf"));
		if (pdfs.length <= this.maxCachedPdfs) return;
		const withTimes = (
			await Promise.all(
				pdfs.map(async (name) => {
					const path = join(this.cacheDir, name);
					const info = await stat(path).catch(() => null);
					return info ? { path, mtime: info.mtimeMs } : null;
				}),
			)
		).filter((entry) => entry !== null);
		withTimes.sort((a, b) => b.mtime - a.mtime);
		await Promise.all(
			withTimes
				.slice(this.maxCachedPdfs)
				.map(({ path }) => rm(path, { force: true })),
		);
	}
}
