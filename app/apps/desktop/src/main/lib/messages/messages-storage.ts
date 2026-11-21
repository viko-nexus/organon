import { lstat, readdir } from "node:fs/promises";
import path from "node:path";

/** Folders of a session that the page downloads again when they are gone. */
const CACHE_FOLDERS = [
	"Cache",
	"Code Cache",
	"GPUCache",
	"DawnGraphiteCache",
	"DawnWebGPUCache",
	path.join("Service Worker", "CacheStorage"),
];

export interface MessagesStorage {
	totalBytes: number;
	cacheBytes: number;
}

async function folderBytes(dir: string): Promise<number> {
	let entries: import("node:fs").Dirent[];
	try {
		entries = await readdir(dir, { withFileTypes: true });
	} catch {
		return 0;
	}
	let total = 0;
	for (const entry of entries) {
		const full = path.join(dir, entry.name);
		if (entry.isDirectory()) {
			total += await folderBytes(full);
		} else if (entry.isFile()) {
			total += (await lstat(full).catch(() => null))?.size ?? 0;
		}
	}
	return total;
}

export async function measureMessagesStorage(
	partitionDir: string,
): Promise<MessagesStorage> {
	const totalBytes = await folderBytes(partitionDir);
	let cacheBytes = 0;
	for (const folder of CACHE_FOLDERS) {
		cacheBytes += await folderBytes(path.join(partitionDir, folder));
	}
	return { totalBytes, cacheBytes };
}

/** Clears what the page downloads again; sign-in, chats and cookies stay. */
export async function cleanMessagesCache(
	messagesSession: Pick<
		Electron.Session,
		"clearCache" | "clearCodeCaches" | "clearStorageData"
	>,
): Promise<void> {
	await messagesSession.clearCache();
	await messagesSession.clearCodeCaches({});
	await messagesSession.clearStorageData({
		storages: ["cachestorage", "shadercache"],
	});
}
