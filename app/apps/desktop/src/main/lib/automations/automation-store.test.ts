import { beforeEach, describe, expect, test } from "bun:test";
// The desktop test preload mocks @organon/local-db, so the real tables come from source.
import {
	automationPromptVersions,
	automationRuns,
	automations,
	automationTriggers,
} from "../../../../../../packages/local-db/src/schema/schema";
import {
	type AutomationStore,
	createAutomationStore,
} from "./automation-store";
import { createTestLocalDb } from "./test-db";

const tables = {
	automations,
	automationTriggers,
	automationRuns,
	automationPromptVersions,
};
const DAILY_9_WIB = {
	kind: "schedule" as const,
	rrule: "FREQ=DAILY;BYHOUR=9;BYMINUTE=0",
	dtstart: "2026-11-01T02:00:00.000Z",
	timezone: "Asia/Jakarta",
};
const HOURLY = { ...DAILY_9_WIB, rrule: "FREQ=HOURLY;BYMINUTE=30" };

let clock: number;
let db: ReturnType<typeof createTestLocalDb>["db"];
let store: AutomationStore;

beforeEach(() => {
	clock = Date.parse("2026-11-18T00:00:00.000Z");
	db = createTestLocalDb().db;
	store = createAutomationStore({
		db,
		tables,
		identity: () => ({ organizationId: "org-1", userId: "user-1" }),
		now: () => clock,
	});
});

function createDaily(
	overrides: Partial<Parameters<AutomationStore["create"]>[0]> = {},
) {
	return store.create({
		name: "Nightly review",
		prompt: "Review open PRs",
		agent: "claude",
		triggers: [{ config: DAILY_9_WIB }],
		...overrides,
	});
}

describe("automation store", () => {
	test("create stores defaults, the next run in the schedule's time zone, and prompt v1", () => {
		const created = createDaily({ group: "Reviews" });

		expect(created).toMatchObject({
			organizationId: "org-1",
			ownerUserId: "user-1",
			tags: ["automation"],
			enabled: true,
			archivedAt: null,
			group: "Reviews",
		});
		// 09:00 in Jakarta is 02:00 UTC; the clock is at 00:00 UTC.
		expect(created.schedule.nextRunAt?.toISOString()).toBe(
			"2026-11-18T02:00:00.000Z",
		);
		expect(created.triggers).toHaveLength(1);
		expect(store.listVersions(created.id).map((v) => v.source)).toEqual([
			"human",
		]);
		expect(createDaily({ group: "reviews" }).group).toBe("Reviews");
	});

	test("an untitled automation with no prompt and no schedule records no version", () => {
		const created = store.create({
			name: "Untitled",
			prompt: "",
			agent: "claude",
		});

		expect(created.triggers).toEqual([]);
		expect(created.schedule.nextRunAt).toBeNull();
		expect(store.listVersions(created.id)).toEqual([]);
	});

	test("update keeps the next run on a rename and recomputes it when the recurrence moves", () => {
		const created = createDaily();
		const [trigger] = created.triggers;
		clock += 60 * 60_000;

		const renamed = store.update({
			id: created.id,
			name: "Morning review",
			triggers: [{ id: trigger?.id, config: DAILY_9_WIB }],
		});
		expect(renamed.name).toBe("Morning review");
		expect(renamed.schedule.nextRunAt).toEqual(created.schedule.nextRunAt);

		const moved = store.update({
			id: created.id,
			triggers: [{ id: trigger?.id, config: HOURLY }],
		});
		expect(moved.triggers[0]?.id).toBe(trigger?.id);
		expect(moved.schedule.nextRunAt?.toISOString()).toBe(
			"2026-11-18T01:30:00.000Z",
		);

		const cleared = store.update({ id: created.id, triggers: [] });
		expect(cleared.triggers).toEqual([]);
	});

	test("prompt edits in one ten-minute window fold into one version", () => {
		const created = createDaily();
		store.update({ id: created.id, prompt: "Review open PRs carefully" });
		store.setPrompt(created.id, "Review open PRs very carefully");
		clock += 11 * 60_000;
		store.setPrompt(created.id, "Review and label open PRs");
		store.setPrompt(created.id, "Review and label open PRs");

		const versions = store.listVersions(created.id);
		expect(versions).toHaveLength(2);
		expect(store.getVersionContent(versions[1]?.id ?? "").content).toBe(
			"Review open PRs very carefully",
		);
		expect(store.getPrompt(created.id)).toBe("Review and label open PRs");
	});

	test("restoring a version puts the prompt back and records the restore", () => {
		const created = createDaily();
		const [first] = store.listVersions(created.id);
		clock += 11 * 60_000;
		store.setPrompt(created.id, "Something else");

		const restored = store.restoreVersion(first?.id ?? "");

		expect(store.getPrompt(created.id)).toBe("Review open PRs");
		expect(restored).toMatchObject({
			source: "restore",
			restoredFromVersionId: first?.id,
		});
		expect(store.listVersions(created.id)).toHaveLength(3);
	});

	test("resuming recomputes the next run from now, so a paused backlog does not fire", () => {
		const created = createDaily();
		store.setEnabled(created.id, false);
		clock = Date.parse("2026-11-20T05:00:00.000Z");

		const resumed = store.setEnabled(created.id, true);

		expect(resumed.enabled).toBe(true);
		expect(resumed.schedule.nextRunAt?.toISOString()).toBe(
			"2026-11-21T02:00:00.000Z",
		);
	});

	test("archive pauses and hides; unarchive keeps it paused; delete needs archive first", () => {
		const created = createDaily();
		db.insert(automationRuns)
			.values({ automationId: created.id, title: "run", status: "dispatched" })
			.run();
		expect(() => store.deleteArchived(created.id)).toThrow(
			"Archive this automation before you delete it.",
		);

		store.archive(created.id);
		expect(store.list()).toEqual([]);
		expect(store.list({ archived: true })[0]).toMatchObject({
			id: created.id,
			enabled: false,
		});
		expect(() => store.setEnabled(created.id, true)).toThrow(/archived/);

		store.unarchive(created.id);
		expect(store.get(created.id)).toMatchObject({
			archivedAt: null,
			enabled: false,
		});

		store.archive(created.id);
		store.deleteArchived(created.id);
		expect(() => store.get(created.id)).toThrow("Automation not found");
		for (const table of [
			automationTriggers,
			automationRuns,
			automationPromptVersions,
		]) {
			expect(db.select().from(table).all()).toEqual([]);
		}
	});

	test("list filters by name and reports the soonest schedule", () => {
		createDaily({ name: "Nightly review" });
		const both = createDaily({
			name: "Dependency check",
			triggers: [{ config: DAILY_9_WIB }, { config: HOURLY }],
		});

		expect(store.list({ name: "DEPEND" }).map((a) => a.id)).toEqual([both.id]);
		expect(both.schedule).toMatchObject({ rrule: HOURLY.rrule });
		expect(both.schedule.nextRunAt?.toISOString()).toBe(
			"2026-11-18T00:30:00.000Z",
		);
	});

	test("rejects schedules it cannot run and unknown ids", () => {
		expect(() =>
			createDaily({
				triggers: [{ config: { ...DAILY_9_WIB, rrule: "NOPE" } }],
			}),
		).toThrow("Invalid schedule: NOPE");
		expect(() =>
			createDaily({
				triggers: [{ config: { ...DAILY_9_WIB, timezone: "Mars/Olympus" } }],
			}),
		).toThrow("Invalid time zone: Mars/Olympus");
		expect(store.list()).toEqual([]);
		expect(() => store.get("missing")).toThrow("Automation not found");
	});

	test("a recorded or settled run tells open windows; a duplicate does not", () => {
		let changes = 0;
		const watched = createAutomationStore({
			db,
			tables,
			identity: () => ({ organizationId: "org-1", userId: "user-1" }),
			now: () => clock,
			onRunsChanged: () => {
				changes += 1;
			},
		});
		const created = createDaily();
		const run = {
			automationId: created.id,
			title: created.name,
			triggerId: null,
			scheduledFor: clock,
			hostId: null,
			status: "dispatching" as const,
		};

		const started = watched.startRun(run);
		watched.startRun(run);
		if (started) watched.finishRun(started.id, { status: "dispatched" });

		expect(changes).toBe(2);
	});
});
