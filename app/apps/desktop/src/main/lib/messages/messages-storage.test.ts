import { afterEach, describe, expect, mock, test } from "bun:test";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { cleanMessagesCache, measureMessagesStorage } from "./messages-storage";

const roots: string[] = [];
afterEach(() => {
	for (const root of roots.splice(0))
		rmSync(root, { recursive: true, force: true });
});

function partitionDir(files: Record<string, number>): string {
	const root = mkdtempSync(path.join(tmpdir(), "messages-storage-"));
	roots.push(root);
	for (const [file, bytes] of Object.entries(files)) {
		const full = path.join(root, file);
		mkdirSync(path.dirname(full), { recursive: true });
		writeFileSync(full, Buffer.alloc(bytes));
	}
	return root;
}

describe("measureMessagesStorage", () => {
	test("adds every file and counts the caches apart", async () => {
		const dir = partitionDir({
			"Cache/Cache_Data/a": 300,
			"Code Cache/js/b": 50,
			"GPUCache/c": 10,
			"Service Worker/CacheStorage/d": 200,
			"Service Worker/ScriptCache/e": 40,
			"IndexedDB/https_web.whatsapp.com_0.indexeddb.leveldb/f": 1000,
			"Local Storage/leveldb/g": 5,
		});
		expect(await measureMessagesStorage(dir)).toEqual({
			totalBytes: 1605,
			cacheBytes: 560,
		});
	});

	test("reports zero for a session that has no folder yet", async () => {
		expect(await measureMessagesStorage("/nonexistent/messages-x-1")).toEqual({
			totalBytes: 0,
			cacheBytes: 0,
		});
	});
});

describe("cleanMessagesCache", () => {
	test("clears caches and leaves sign-in data alone", async () => {
		const session = {
			clearCache: mock(async () => {}),
			clearCodeCaches: mock(async (_options: object) => {}),
			clearStorageData: mock(async (_options: object) => {}),
		};
		await cleanMessagesCache(session);
		expect(session.clearCache).toHaveBeenCalledTimes(1);
		expect(session.clearCodeCaches).toHaveBeenCalledWith({});
		expect(session.clearStorageData).toHaveBeenCalledWith({
			storages: ["cachestorage", "shadercache"],
		});
	});
});
