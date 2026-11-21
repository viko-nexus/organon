import { afterEach, describe, expect, mock, test } from "bun:test";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { trimBrowserCache } from "./browser-cache";

const MB = 1024 * 1024;
const roots: string[] = [];
afterEach(() => {
	for (const root of roots.splice(0))
		rmSync(root, { recursive: true, force: true });
});

function partitionDir(files: Record<string, number>): string {
	const root = mkdtempSync(path.join(tmpdir(), "browser-cache-"));
	roots.push(root);
	for (const [file, bytes] of Object.entries(files)) {
		const full = path.join(root, file);
		mkdirSync(path.dirname(full), { recursive: true });
		writeFileSync(full, Buffer.alloc(bytes));
	}
	return root;
}

function fakeSession() {
	const calls: string[] = [];
	return {
		calls,
		session: {
			clearCache: mock(async () => {
				calls.push("cache");
			}),
			clearCodeCaches: mock(async () => {
				calls.push("code");
			}),
			clearStorageData: mock(async () => {
				calls.push("storage");
			}),
		},
	};
}

describe("trimBrowserCache", () => {
	test("clears the browser's caches once they pass the limit", async () => {
		const dir = partitionDir({
			"Cache/Cache_Data/a": 2 * MB,
			"Code Cache/js/b": 1 * MB,
			"Local Storage/leveldb/c": 5 * MB,
		});
		const { session, calls } = fakeSession();
		const result = await trimBrowserCache({
			partitionDir: dir,
			session,
			limitMb: 2,
		});
		expect(result).toEqual({ cleaned: true, cacheBytes: 3 * MB });
		expect(calls).toEqual(["cache", "code", "storage"]);
	});

	test("leaves caches under the limit, and sign-ins and site data always", async () => {
		const dir = partitionDir({
			"Cache/Cache_Data/a": 1 * MB,
			"Local Storage/leveldb/c": 50 * MB,
		});
		const { session, calls } = fakeSession();
		const result = await trimBrowserCache({
			partitionDir: dir,
			session,
			limitMb: 2,
		});
		expect(result).toEqual({ cleaned: false, cacheBytes: 1 * MB });
		expect(calls).toEqual([]);
	});
});
