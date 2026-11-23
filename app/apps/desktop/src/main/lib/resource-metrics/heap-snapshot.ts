import { chmod, mkdir, readdir, rm, statfs } from "node:fs/promises";
import path from "node:path";
import v8 from "node:v8";
import { ORGANON_HOME_DIR } from "../app-environment";

const MB = 1024 * 1024;
const FILE_PATTERN = /^main-heap-.+\.heapsnapshot$/;

export interface HeapSnapshotOptions {
	dir: string;
	thresholdBytes: number;
	keep: number;
	minFreeDiskBytes: number;
	freeDiskBytes: (dir: string) => Promise<number>;
	write: (file: string) => unknown;
	now: () => Date;
}

/**
 * Returns a check to call with the main process's heap size. The first time
 * it passes the threshold, it writes one heap snapshot (once per run) and
 * keeps only the newest `keep` snapshots. Snapshots hold whatever the heap
 * holds, tokens included, so the folder and files are private.
 */
export function createHeapSnapshotTrigger(
	options: HeapSnapshotOptions,
): (heapUsedBytes: number) => Promise<string | null> {
	let taken = false;
	return async (heapUsedBytes) => {
		if (taken || heapUsedBytes < options.thresholdBytes) return null;
		taken = true;
		await mkdir(options.dir, { recursive: true, mode: 0o700 });
		await chmod(options.dir, 0o700);
		const free = await options.freeDiskBytes(options.dir);
		if (free < options.minFreeDiskBytes) {
			console.warn(
				`[heap-snapshot] main heap ${Math.round(heapUsedBytes / MB)} MB; skipped, ${Math.round(free / MB)} MB free on disk`,
			);
			return null;
		}
		const stamp = options.now().toISOString().replace(/[:.]/g, "-");
		const file = path.join(options.dir, `main-heap-${stamp}.heapsnapshot`);
		await options.write(file);
		await chmod(file, 0o600);
		const snapshots = (await readdir(options.dir))
			.filter((name) => FILE_PATTERN.test(name))
			.sort();
		await Promise.all(
			snapshots
				.slice(0, Math.max(0, snapshots.length - options.keep))
				.map((name) => rm(path.join(options.dir, name), { force: true })),
		);
		console.warn(
			`[heap-snapshot] main heap ${Math.round(heapUsedBytes / MB)} MB; wrote ${file}`,
		);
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
