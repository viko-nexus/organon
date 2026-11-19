import { afterEach, beforeEach, describe, expect, it } from "bun:test";
import { createHash } from "node:crypto";
import {
	existsSync,
	mkdirSync,
	mkdtempSync,
	readdirSync,
	rmSync,
	utimesSync,
	writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { basename, join } from "node:path";
import {
	ConversionFailedError,
	ConverterMissingError,
	DocumentPdfConverter,
	InputTooLargeError,
	type RunSoffice,
} from "./document-pdf-converter";

let root: string;
let cacheDir: string;

beforeEach(() => {
	root = mkdtempSync(join(tmpdir(), "document-pdf-converter-"));
	cacheDir = join(root, "cache");
});

afterEach(() => {
	rmSync(root, { recursive: true, force: true });
});

function writeDocument(name: string, content: string): string {
	const path = join(root, name);
	writeFileSync(path, content);
	return path;
}

/** Stands in for LibreOffice: writes `<stem>.pdf` into --outdir. */
function fakeSoffice(calls: string[][], pdfText = "%PDF-fake"): RunSoffice {
	return async ({ args }) => {
		calls.push(args);
		const outDir = args[args.indexOf("--outdir") + 1] as string;
		const input = args[args.length - 1] as string;
		const stem = basename(input).replace(/\.[^.]+$/, "");
		writeFileSync(join(outDir, `${stem}.pdf`), `${pdfText}:${input}`);
	};
}

function converter(
	run: RunSoffice,
	options: { maxCachedPdfs?: number; maxInputBytes?: number } = {},
) {
	return new DocumentPdfConverter({
		cacheDir,
		findSoffice: () => "/fake/soffice",
		run,
		...options,
	});
}

describe("DocumentPdfConverter", () => {
	it("converts with a private LibreOffice profile and returns the PDF", async () => {
		const calls: string[][] = [];
		const input = writeDocument("Report Q3.docx", "docx bytes");

		const pdf = await converter(fakeSoffice(calls)).toPdf(input);

		expect(pdf.toString()).toStartWith("%PDF-fake");
		expect(calls).toHaveLength(1);
		const args = calls[0] as string[];
		expect(args).toContain("--headless");
		expect(args.slice(args.indexOf("--convert-to"), -3)).toEqual([
			"--convert-to",
			"pdf",
		]);
		const profileArg = args.find((arg) =>
			arg.startsWith("-env:UserInstallation=file://"),
		);
		expect(profileArg).toContain(encodeURI(join(cacheDir, "profile")));
		expect(args[args.length - 1]).toEndWith(".docx");
	});

	it("serves the same content from the cache without running LibreOffice again", async () => {
		const calls: string[][] = [];
		const first = writeDocument("a.pptx", "same bytes");
		const copy = writeDocument("copy of a.pptx", "same bytes");
		const instance = converter(fakeSoffice(calls));

		const one = await instance.toPdf(first);
		const two = await instance.toPdf(copy);

		expect(calls).toHaveLength(1);
		expect(two.equals(one)).toBe(true);
	});

	it("converts again when the file content changes", async () => {
		const calls: string[][] = [];
		const input = writeDocument("a.docx", "version 1");
		const instance = converter(fakeSoffice(calls));
		await instance.toPdf(input);

		writeFileSync(input, "version 2");
		await instance.toPdf(input);

		expect(calls).toHaveLength(2);
	});

	it("runs one LibreOffice at a time, and once for concurrent requests of one file", async () => {
		let running = 0;
		let maxRunning = 0;
		const calls: string[][] = [];
		const inner = fakeSoffice(calls);
		const run: RunSoffice = async (input) => {
			running++;
			maxRunning = Math.max(maxRunning, running);
			await new Promise((resolve) => setTimeout(resolve, 5));
			await inner(input);
			running--;
		};
		const a = writeDocument("a.docx", "a");
		const b = writeDocument("b.docx", "b");
		const instance = converter(run);

		await Promise.all([
			instance.toPdf(a),
			instance.toPdf(a),
			instance.toPdf(b),
		]);

		expect(maxRunning).toBe(1);
		expect(calls).toHaveLength(2);
	});

	it("reports a missing LibreOffice", async () => {
		const instance = new DocumentPdfConverter({
			cacheDir,
			findSoffice: () => null,
			run: fakeSoffice([]),
		});
		expect(instance.isAvailable()).toBe(false);
		await expect(
			instance.toPdf(writeDocument("a.docx", "a")),
		).rejects.toBeInstanceOf(ConverterMissingError);
	});

	it("fails when LibreOffice writes no PDF, and leaves no work folder behind", async () => {
		const input = writeDocument("broken.docx", "broken");
		const instance = converter(async () => {});

		await expect(instance.toPdf(input)).rejects.toBeInstanceOf(
			ConversionFailedError,
		);
		expect(
			readdirSync(cacheDir).filter((name) => name.startsWith("work-")),
		).toEqual([]);
	});

	it("keeps only the most recently used PDFs", async () => {
		const instance = converter(fakeSoffice([]), { maxCachedPdfs: 2 });
		const cached = (content: string) =>
			join(
				cacheDir,
				`${createHash("sha256").update(content).digest("hex")}.pdf`,
			);
		await instance.toPdf(writeDocument("a.docx", "a"));
		await instance.toPdf(writeDocument("b.docx", "b"));
		const hourAgo = Date.now() / 1000 - 3600;
		utimesSync(cached("a"), hourAgo, hourAgo);

		await instance.toPdf(writeDocument("c.docx", "c"));

		expect(existsSync(cached("a"))).toBe(false);
		expect(existsSync(cached("b"))).toBe(true);
		expect(existsSync(cached("c"))).toBe(true);
	});
	it("refuses a file over the size cap without running LibreOffice", async () => {
		const calls: string[][] = [];
		const instance = converter(fakeSoffice(calls), { maxInputBytes: 4 });

		await expect(
			instance.toPdf(writeDocument("big.pptx", "12345")),
		).rejects.toBeInstanceOf(InputTooLargeError);
		expect(calls).toHaveLength(0);
	});

	it("converts again when a cached PDF disappeared", async () => {
		const calls: string[][] = [];
		const instance = converter(fakeSoffice(calls));
		const input = writeDocument("a.docx", "a");
		await instance.toPdf(input);
		for (const name of readdirSync(cacheDir)) {
			if (name.endsWith(".pdf")) rmSync(join(cacheDir, name));
		}

		const pdf = await instance.toPdf(input);

		expect(pdf.toString()).toStartWith("%PDF-fake");
		expect(calls).toHaveLength(2);
	});

	it("sweeps work folders left by an interrupted conversion", async () => {
		mkdirSync(join(cacheDir, "work-left-behind"), { recursive: true });
		writeFileSync(join(cacheDir, "work-left-behind", "document.docx"), "x");

		await converter(fakeSoffice([])).toPdf(writeDocument("a.docx", "a"));

		expect(existsSync(join(cacheDir, "work-left-behind"))).toBe(false);
	});
});
