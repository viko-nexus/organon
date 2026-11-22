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
import {
	type AutomationDispatcher,
	createAutomationDispatcher,
	type RunCause,
} from "./dispatcher";
import type { HostCaller } from "./host-caller";
import { createAutomationScheduler } from "./scheduler";
import { createTestLocalDb } from "./test-db";

const HOURLY_AT_30 = {
	kind: "schedule" as const,
	rrule: "FREQ=HOURLY;BYMINUTE=30",
	dtstart: "2026-11-01T00:00:00.000Z",
	timezone: "UTC",
};

let clock: number;
let db: ReturnType<typeof createTestLocalDb>["db"];
let store: AutomationStore;
let dispatched: RunCause[];
let dispatcher: AutomationDispatcher;
let release: () => void;
/** Holds host calls open until `release`, to overlap ticks. */
let hold: () => void;

beforeEach(() => {
	clock = Date.parse("2026-11-18T00:00:00.000Z");
	db = createTestLocalDb().db;
	store = createAutomationStore({
		db,
		tables: {
			automations,
			automationTriggers,
			automationRuns,
			automationPromptVersions,
		},
		identity: () => ({ organizationId: "org", userId: "user" }),
		now: () => clock,
	});
	dispatched = [];
	let gate = Promise.resolve();
	release = () => {};
	const host: HostCaller = {
		query: async () => ({ supported: false }) as never,
		mutation: async <T>(procedure: string) => {
			await gate;
			return (
				procedure === "agents.run"
					? { sessionId: "terminal-1" }
					: { workspace: { id: "workspace-1" } }
			) as T;
		},
	};
	const real = createAutomationDispatcher({
		store,
		host: async () => host,
		machineId: () => "machine-1",
		chatEnabled: () => false,
		now: () => new Date(clock),
	});
	dispatcher = {
		...real,
		dispatch: (automation, cause) => {
			dispatched.push(cause);
			return real.dispatch(automation, cause);
		},
	};
	hold = () => {
		gate = new Promise((resolve) => {
			release = resolve;
		});
	};
});

function hourly(
	overrides: Partial<Parameters<AutomationStore["create"]>[0]> = {},
) {
	return store.create({
		name: "Hourly check",
		prompt: "Check the build",
		agent: "claude",
		triggers: [{ config: HOURLY_AT_30 }],
		...overrides,
	});
}

const scheduler = (wake?: (listener: () => void) => () => void) =>
	createAutomationScheduler({
		store,
		dispatcher,
		now: () => clock,
		onWake: wake,
	});

describe("automation scheduler", () => {
	test("a due schedule runs once and moves to its next occurrence", async () => {
		const created = hourly();
		clock = Date.parse("2026-11-18T00:30:20.000Z");

		const first = await scheduler().tick();
		const second = await scheduler().tick();

		expect(first.dispatched.map((outcome) => outcome.status)).toEqual([
			"dispatched",
		]);
		expect(dispatched[0]?.scheduledFor.toISOString()).toBe(
			"2026-11-18T00:30:00.000Z",
		);
		expect(second.dispatched).toEqual([]);
		expect(store.get(created.id).schedule.nextRunAt?.toISOString()).toBe(
			"2026-11-18T01:30:00.000Z",
		);
	});

	test("a run more than ten minutes late is recorded as missed, once, and not started", async () => {
		const created = hourly();
		clock = Date.parse("2026-11-18T05:45:00.000Z");

		const result = await scheduler().tick();

		expect(result).toEqual({ dispatched: [], missed: 1 });
		expect(dispatched).toEqual([]);
		expect(db.select().from(automationRuns).all()).toMatchObject([
			{ status: "skipped_offline", errorCode: "host_offline" },
		]);
		expect(store.get(created.id).schedule.nextRunAt?.toISOString()).toBe(
			"2026-11-18T06:30:00.000Z",
		);
	});

	test("paused and archived automations do not run", async () => {
		const paused = hourly();
		const archived = hourly();
		store.setEnabled(paused.id, false);
		store.archive(archived.id);
		clock = Date.parse("2026-11-18T00:31:00.000Z");

		expect(await scheduler().tick()).toEqual({ dispatched: [], missed: 0 });
	});

	test("an overlapping tick shares the running one instead of starting twice", async () => {
		hourly();
		clock = Date.parse("2026-11-18T00:30:05.000Z");
		hold();
		const instance = scheduler();

		const first = instance.tick();
		const second = instance.tick();
		release();

		expect(second).toBe(first);
		expect((await first).dispatched).toHaveLength(1);
		expect(dispatched).toHaveLength(1);
	});

	test("start ticks at once and on wake; stop removes the wake listener", async () => {
		hourly();
		clock = Date.parse("2026-11-18T00:30:05.000Z");
		let wake: (() => void) | null = null;
		let removed = false;
		const instance = scheduler((listener) => {
			wake = listener;
			return () => {
				removed = true;
			};
		});

		instance.start();
		await instance.tick();
		expect(dispatched).toHaveLength(1);

		clock = Date.parse("2026-11-18T01:30:05.000Z");
		(wake as (() => void) | null)?.();
		await instance.tick();
		expect(dispatched).toHaveLength(2);

		instance.stop();
		expect(removed).toBe(true);
	});

	test("a hold delays due runs and its time does not count toward missed", async () => {
		hourly();
		const instance = scheduler();
		clock = Date.parse("2026-11-18T00:29:00.000Z");
		instance.hold();
		clock = Date.parse("2026-11-18T00:30:20.000Z");
		expect(await instance.tick()).toEqual({ dispatched: [], missed: 0 });
		clock = Date.parse("2026-11-18T00:55:00.000Z");
		instance.release();
		const result = await instance.tick();
		expect(result.missed).toBe(0);
		expect(dispatched).toHaveLength(1);
	});

	test("a run already late before the hold still counts as missed", async () => {
		hourly();
		const instance = scheduler();
		clock = Date.parse("2026-11-18T00:45:00.000Z");
		instance.hold();
		clock = Date.parse("2026-11-18T00:50:00.000Z");
		instance.release();
		expect((await instance.tick()).missed).toBe(1);
	});
});
