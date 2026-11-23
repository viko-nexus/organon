import { chmod, mkdir, readdir, rename, rm, statfs } from "node:fs/promises";
import path from "node:path";
import v8 from "node:v8";
import {
	ORGANON_HOME_DIR,
	ORGANON_HOME_DIR_MODE,
	ORGANON_SENSITIVE_FILE_MODE,
} from "../app-environment";

const MB = 1024 * 1024;
const SNAPSHOT = /^main-heap-.+\.heapsnapshot$/;
const PARTIAL = /^main-heap-.+\.heapsnapshot\.partial$/;

export interface HeapSnapshotOptions {
	dir: string;
	thresholdBytes: number;
	keep: number;
	minFreeDiskBytes: number;
	freeDiskBytes: (dir: string) => Promise<number>;
	write: (file: string) => unknown;
	now: () => Date;
}

/** Deletes unfinished snapshots and all but the newest `keep - 1` finished ones. */
async function prune(dir: string, keep: number): Promise<void> {
	const names = await readdir(dir);
	const finished = names.filter((name) => SNAPSHOT.test(name)).sort();
	const doomed = [
		...names.filter((name) => PARTIAL.test(name)),
		...finished.slice(0, Math.max(0, finished.length - (keep - 1))),
	];
	await Promise.all(
		doomed.map((name) => rm(path.join(dir, name), { force: true })),
	);
}

/**
 * Returns a check to call with the main process's heap size. The first time
 * it passes the threshold, it writes one heap snapshot (once per run, never
 * retried) and keeps the newest `keep`. Snapshots hold whatever the heap
 * holds, tokens included, so the folder and files are private. A snapshot is
 * written under `.partial` and renamed when complete.
 */
export function createHeapSnapshotTrigger(
	options: HeapSnapshotOptions,
): (heapUsedBytes: number) => Promise<string | null> {
	let taken = false;
	return async (heapUsedBytes) => {
		if (taken || heapUsedBytes < options.thresholdBytes) return null;
		taken = true;
		const heapMb = Math.round(heapUsedBytes / MB);
		await mkdir(options.dir, { recursive: true, mode: ORGANON_HOME_DIR_MODE });
		await chmod(options.dir, ORGANON_HOME_DIR_MODE);
		const free = await options.freeDiskBytes(options.dir);
		if (free < options.minFreeDiskBytes) {
			console.warn(
				`[heap-snapshot] main heap ${heapMb} MB; skipped, ${Math.round(free / MB)} MB free on disk`,
			);
			return null;
		}
		await prune(options.dir, options.keep);
		const stamp = options.now().toISOString().replace(/[:.]/g, "-");
		const file = path.join(options.dir, `main-heap-${stamp}.heapsnapshot`);
		const partial = `${file}.partial`;
		console.warn(
			`[heap-snapshot] main heap ${heapMb} MB; writing ${file} (the main process pauses)`,
		);
		const started = Date.now();
		await options.write(partial);
		await chmod(partial, ORGANON_SENSITIVE_FILE_MODE);
		await rename(partial, file);
		console.warn(`[heap-snapshot] wrote ${file} in ${Date.now() - started} ms`);
		return file;
	};
}

/**
 * Normal main-process heap is 40–170 MB. On 2026-11-23 it grew past 400 MB at
 * 12:20 and to 2.25 GB before the process aborted at 12:52.
 */
export function mainHeapSnapshotTrigger() {
	return createHeapSnapshotTrigger({
		dir: path.join(ORGANON_HOME_DIR, "diagnostics"),
		thresholdBytes: 400 * MB,
		keep: 2,
		minFreeDiskBytes: 5 * 1024 * MB,
		freeDiskBytes: async (dir) => {
			const stats = await statfs(dir);
			return stats.bavail * stats.bsize;
		},
		write: (file) => v8.writeHeapSnapshot(file),
		now: () => new Date(),
	});
}
