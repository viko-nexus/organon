import { shouldCleanCache } from "shared/messages/storage";
import {
	cleanMessagesCache,
	measureMessagesStorage,
} from "../messages/messages-storage";

/**
 * The browser panes' download caches may grow to this before Organon clears
 * them at start. Sign-ins, cookies and site data are never touched.
 */
export const BROWSER_CACHE_LIMIT_MB = 300;

export async function trimBrowserCache(options: {
	partitionDir: string;
	session: Parameters<typeof cleanMessagesCache>[0];
	limitMb?: number;
}): Promise<{ cleaned: boolean; cacheBytes: number }> {
	const { cacheBytes } = await measureMessagesStorage(options.partitionDir);
	if (
		!shouldCleanCache(cacheBytes, options.limitMb ?? BROWSER_CACHE_LIMIT_MB)
	) {
		return { cleaned: false, cacheBytes };
	}
	await cleanMessagesCache(options.session);
	return { cleaned: true, cacheBytes };
}
