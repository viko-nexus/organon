// Test vectors for app-rs/crates/host/src/file_watch.rs, written by the TypeScript original
// (app/packages/workspace-fs/src/watch-event-coalescing.ts). Run from the repository root:
//
//   bun run app-rs/scripts/watch-event-vectors.ts [out.json]
//
// The default output is app-rs/crates/host/tests/watch_event_vectors.json. Every random choice
// comes from a fixed seed, so a run on the same tree writes the same file.

import { writeFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import {
	coalesceWatchEvents,
	type InternalWatchEvent,
	reconcileRenameEvents,
} from "../../app/packages/workspace-fs/src/watch-event-coalescing.ts";

const repoRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");
const outPath =
	process.argv[2] ??
	path.join(repoRoot, "app-rs/crates/host/tests/watch_event_vectors.json");

// mulberry32
function random(seed: number): () => number {
	let a = seed;
	return () => {
		a = (a + 0x6d2b79f5) | 0;
		let t = Math.imul(a ^ (a >>> 15), 1 | a);
		t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
		return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
	};
}

const next = random(13);
const pick = <T>(items: readonly T[]): T =>
	items[Math.floor(next() * items.length)] as T;

const paths = [
	"/r/a.txt",
	"/r/b.txt",
	"/r/src/a.txt",
	"/r/src/c.ts",
	"/r/dir",
	"/r/src/dir",
	"/r/other/a.txt",
];
const nativeKinds = ["create", "update", "delete"] as const;
const directories = [true, false, undefined] as const;

const coalesce = [];
for (let i = 0; i < 200; i += 1) {
	const length = 1 + Math.floor(next() * 8);
	const events = Array.from({ length }, () => ({
		type: pick(nativeKinds),
		path: pick(paths),
	}));
	coalesce.push({ events, coalesced: coalesceWatchEvents(events) });
}

const reconcile = [];
for (let i = 0; i < 300; i += 1) {
	const length = 1 + Math.floor(next() * 6);
	const events: InternalWatchEvent[] = Array.from({ length }, () => {
		const isDirectory = pick(directories);
		return {
			kind: pick(["create", "delete", "create", "delete", "update"] as const),
			absolutePath: pick(paths),
			...(isDirectory === undefined ? {} : { isDirectory }),
		};
	});
	reconcile.push({ events, reconciled: reconcileRenameEvents(events) });
}

writeFileSync(outPath, `${JSON.stringify({ coalesce, reconcile }, null, "\t")}\n`);
console.log(`wrote ${coalesce.length + reconcile.length} vectors to ${outPath}`);
