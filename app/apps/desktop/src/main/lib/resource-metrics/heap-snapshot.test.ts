import { afterEach, describe, expect, it } from "bun:test";
import { mkdir, mkdtemp, readdir, rm, stat, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import { createHeapSnapshotTrigger } from "./heap-snapshot";

const MB = 1024 * 1024;
const dirs: string[] = [];

async function setup(overrides: { freeDisk?: number; keep?: number } = {}) {
	const root = await mkdtemp(path.join(tmpdir(), "heap-snapshot-"));
	dirs.push(root);
	const dir = path.join(root, "diagnostics");
	const written: string[] = [];
	let minute = 0;
	const check = createHeapSnapshotTrigger({
		dir,
		thresholdBytes: 400 * MB,
		keep: overrides.keep ?? 2,
		minFreeDiskBytes: 5 * 1024 * MB,
		freeDiskBytes: async () => overrides.freeDisk ?? 50 * 1024 * MB,
		write: (file) => {
			written.push(file);
			return writeFile(file, "{}");
		},
		now: () => new Date(Date.UTC(2026, 10, 23, 4, 20 + minute++)),
	});
	return { dir, written, check };
}

afterEach(async () => {
	await Promise.all(
		dirs.splice(0).map((dir) => rm(dir, { recursive: true, force: true })),
	);
});

describe("createHeapSnapshotTrigger", () => {
	it("writes nothing while the heap is under the threshold", async () => {
		const { written, check } = await setup();
		expect(await check(399 * MB)).toBeNull();
		expect(written).toEqual([]);
	});

	it("writes one private snapshot per run once the heap passes the threshold", async () => {
		const { dir, written, check } = await setup();
		const file = await check(417 * MB);
		expect(file).toBe(
			path.join(dir, "main-heap-2026-11-23T04-20-00-000Z.heapsnapshot"),
		);
		expect(await check(2253 * MB)).toBeNull();
		expect(written).toHaveLength(1);
		expect((await stat(dir)).mode & 0o777).toBe(0o700);
		expect((await stat(file as string)).mode & 0o777).toBe(0o600);
	});

	it("keeps only the newest snapshots", async () => {
		const { dir, check } = await setup({ keep: 2 });
		await mkdir(dir, { recursive: true });
		for (const day of ["20", "21", "22"]) {
			await writeFile(
				path.join(dir, `main-heap-2026-11-${day}T00-00-00-000Z.heapsnapshot`),
				"{}",
			);
		}
		await writeFile(path.join(dir, "notes.txt"), "kept");
		await check(500 * MB);
		expect((await readdir(dir)).sort()).toEqual([
			"main-heap-2026-11-22T00-00-00-000Z.heapsnapshot",
			"main-heap-2026-11-23T04-20-00-000Z.heapsnapshot",
			"notes.txt",
		]);
	});

	it("skips the snapshot when the disk is nearly full", async () => {
		const { written, check } = await setup({ freeDisk: 1024 * MB });
		expect(await check(500 * MB)).toBeNull();
		expect(written).toEqual([]);
	});
});
