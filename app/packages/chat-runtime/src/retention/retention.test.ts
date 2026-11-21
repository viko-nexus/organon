import { afterEach, describe, expect, test } from "bun:test";
import { eq } from "drizzle-orm";
import { chatJournal, chatSessionsLocal, chatSyncState } from "../db";
import type { ChatRuntime } from "../index";
import { insertSessionRow } from "../projection";
import { createTestRuntime } from "../testing/testRuntime";

const DAY = 24 * 60 * 60 * 1000;
const NOW = Date.UTC(2026, 10, 21);
let runtime: ChatRuntime | null = null;

afterEach(async () => {
	await runtime?.dispose();
	runtime = null;
});

function addSession(rt: ChatRuntime, sessionId: string, updatedAt: number) {
	insertSessionRow(rt.db, {
		sessionId,
		scopeId: "workspace-1",
		harness: "claude-acp",
		epoch: "e1",
		status: "idle",
		updatedAt,
		closedAt: null,
	});
	rt.db
		.insert(chatJournal)
		.values({ sessionId, epoch: "e1", seq: 1, ts: updatedAt, eventJson: "{}" })
		.run();
	rt.db
		.insert(chatSyncState)
		.values({ sessionId, epoch: "e1", pushedSeq: 0, updatedAt })
		.run();
}

const sessionIds = (rt: ChatRuntime) =>
	rt.db
		.select({ id: chatSessionsLocal.sessionId })
		.from(chatSessionsLocal)
		.all()
		.map((row) => row.id)
		.sort();

describe("purgeInactive", () => {
	test("deletes chats with no activity since the cutoff, with their history", () => {
		runtime = createTestRuntime();
		addSession(runtime, "old", NOW - 100 * DAY);
		addSession(runtime, "recent", NOW - 10 * DAY);

		const purged = runtime.purgeInactive({ before: NOW - 90 * DAY });

		expect(purged).toBe(1);
		expect(sessionIds(runtime)).toEqual(["recent"]);
		for (const table of [chatJournal, chatSyncState]) {
			expect(
				runtime.db.select().from(table).where(eq(table.sessionId, "old")).all(),
			).toEqual([]);
		}
	});

	test("keeps a chat the caller still needs, such as one waiting to resume", () => {
		runtime = createTestRuntime();
		addSession(runtime, "waiting", NOW - 200 * DAY);
		addSession(runtime, "old", NOW - 200 * DAY);

		const purged = runtime.purgeInactive({
			before: NOW - 90 * DAY,
			keep: (sessionId) => sessionId === "waiting",
		});

		expect(purged).toBe(1);
		expect(sessionIds(runtime)).toEqual(["waiting"]);
	});
});
