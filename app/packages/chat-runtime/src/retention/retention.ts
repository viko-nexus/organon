import { eq, lt } from "drizzle-orm";
import type { ChatDb } from "../db";
import { chatSessionsLocal, chatSyncState } from "../db";
import type { ChatJournal } from "../journal";
import { isRustSession } from "../ownership";
import type { LiveSessionRegistry } from "../sessions";
import type { SubagentItems } from "../stream";

export type PurgeInactiveOptions = {
	/** Chats whose last activity is before this time (ms) are deleted. */
	before: number;
	/** A chat the caller still needs, such as one waiting to resume, stays. */
	keep?: (sessionId: string) => boolean;
};

/**
 * Deletes chats with no activity since `before`, with their whole history,
 * then rewrites the file so the deleted text is gone from disk. A running
 * chat is never deleted. Returns how many chats were deleted.
 */
export function purgeInactiveSessions(
	parts: {
		db: ChatDb;
		journal: ChatJournal;
		live: LiveSessionRegistry;
		subagentItems: SubagentItems;
	},
	options: PurgeInactiveOptions,
): number {
	const { db, journal, live, subagentItems } = parts;
	const expired = db
		.select({ sessionId: chatSessionsLocal.sessionId })
		.from(chatSessionsLocal)
		.where(lt(chatSessionsLocal.updatedAt, options.before))
		.all()
		.map((row) => row.sessionId)
		.filter(
			(sessionId) =>
				!isRustSession(sessionId) &&
				!live.get(sessionId) &&
				!options.keep?.(sessionId),
		);
	for (const sessionId of expired) {
		journal.discard(sessionId);
		subagentItems.forget(sessionId);
		db.delete(chatSyncState)
			.where(eq(chatSyncState.sessionId, sessionId))
			.run();
	}
	if (expired.length > 0) db.$client.exec("VACUUM");
	return expired.length;
}
