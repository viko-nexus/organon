import { describe, expect, test } from "bun:test";
import { eq } from "drizzle-orm";
// The desktop test preload mocks @organon/local-db, so the real tables come from source.
import {
	automationPromptVersions,
	automationRuns,
	automations,
	automationTriggers,
} from "../../../../../../packages/local-db/src/schema/schema";
import { createTestLocalDb } from "./test-db";

function insertAutomation(db: ReturnType<typeof createTestLocalDb>["db"]) {
	return db
		.insert(automations)
		.values({
			organizationId: "org",
			ownerUserId: "user",
			name: "Nightly review",
			prompt: "Review open PRs",
			agent: "claude",
		})
		.returning()
		.get();
}

describe("automation tables", () => {
	test("an automation gets its defaults and a schedule trigger keeps its config", () => {
		const { db } = createTestLocalDb();
		const automation = insertAutomation(db);
		const config = {
			kind: "schedule" as const,
			rrule: "FREQ=DAILY;BYHOUR=9;BYMINUTE=0",
			dtstart: "2026-11-18T09:00:00.000Z",
			timezone: "Asia/Jakarta",
		};
		db.insert(automationTriggers)
			.values({
				automationId: automation.id,
				kind: "schedule",
				config,
				nextRunAt: 1_000,
			})
			.run();

		expect(automation).toMatchObject({
			tags: ["automation"],
			enabled: true,
			reuseWorkspace: false,
			continueAgentSession: false,
			archivedAt: null,
		});
		const trigger = db
			.select()
			.from(automationTriggers)
			.where(eq(automationTriggers.automationId, automation.id))
			.get();
		expect(trigger?.config).toEqual(config);
	});

	test("one run per automation and scheduled time; manual runs are not limited", () => {
		const { db } = createTestLocalDb();
		const { id } = insertAutomation(db);
		const run = (scheduledFor: number | null) =>
			db
				.insert(automationRuns)
				.values({
					automationId: id,
					title: "Nightly review",
					scheduledFor,
					status: "dispatching",
				})
				.run();

		run(60_000);
		expect(() => run(60_000)).toThrow(/UNIQUE/);
		run(null);
		run(null);
		expect(db.select().from(automationRuns).all()).toHaveLength(3);
	});

	test("one prompt version per author and time window, except restores", () => {
		const { db } = createTestLocalDb();
		const { id } = insertAutomation(db);
		const version = (source: "human" | "restore") =>
			db
				.insert(automationPromptVersions)
				.values({
					automationId: id,
					authorUserId: "user",
					windowBucket: 7,
					content: "Review open PRs",
					contentHash: "hash",
					source,
				})
				.run();

		version("human");
		expect(() => version("human")).toThrow(/UNIQUE/);
		version("restore");
		version("restore");
		expect(db.select().from(automationPromptVersions).all()).toHaveLength(3);
	});
});
