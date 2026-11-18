import { afterAll, beforeEach, describe, expect, test } from "bun:test";
import type { Server } from "node:http";
import type { AddressInfo } from "node:net";
import { createTRPCClient, httpBatchLink, TRPCClientError } from "@trpc/client";
import superjson from "superjson";
// The desktop test preload mocks @organon/local-db, so the real tables come from source.
import {
	automationPromptVersions,
	automationRuns,
	automations,
	automationTriggers,
} from "../../../../../../packages/local-db/src/schema/schema";
import { createLocalIdentity } from "../local-api/identity";
import { startLocalApiServer } from "../local-api/server";
import { createAutomationProcedures } from "./automation-procedures";
import { createAutomationStore } from "./automation-store";
import { createAutomationDispatcher } from "./dispatcher";
import type { HostCaller } from "./host-caller";
import { createTestLocalDb } from "./test-db";

const identity = createLocalIdentity();
const NOW = Date.parse("2026-11-18T00:00:33.000Z");
const DAILY_9_WIB = {
	kind: "schedule" as const,
	rrule: "FREQ=DAILY;BYHOUR=9;BYMINUTE=0",
	dtstart: "2026-11-01T02:00:00.000Z",
	timezone: "Asia/Jakarta",
};

let clock = NOW;
let hostOnline = true;
const fakeHost: HostCaller = {
	query: async () => ({ supported: false }) as never,
	mutation: async <T>(procedure: string) =>
		(procedure === "agents.run"
			? { sessionId: "terminal-1" }
			: { workspace: { id: "workspace-1" } }) as T,
};
let db: ReturnType<typeof createTestLocalDb>["db"];
let server: Server | null = null;
// biome-ignore lint/suspicious/noExplicitAny: the local router has no static type
let api: any;

async function serve() {
	server?.close();
	clock = NOW;
	hostOnline = true;
	db = createTestLocalDb().db;
	const store = createAutomationStore({
		db,
		tables: {
			automations,
			automationTriggers,
			automationRuns,
			automationPromptVersions,
		},
		identity: () => ({
			organizationId: identity.organizationId,
			userId: identity.userId,
		}),
		now: () => clock,
	});
	server = await startLocalApiServer(
		identity,
		"http://127.0.0.1:0",
		() => {},
		createAutomationProcedures(store, {
			userName: () => identity.userName,
			now: () => new Date(clock),
			dispatcher: createAutomationDispatcher({
				store,
				host: async () => (hostOnline ? fakeHost : null),
				machineId: () => "machine-1",
				chatEnabled: () => false,
				now: () => new Date(clock),
			}),
		}),
	);
	api = createTRPCClient({
		links: [
			httpBatchLink({
				url: `http://127.0.0.1:${(server.address() as AddressInfo).port}/api/trpc`,
				transformer: superjson,
				headers: { authorization: `Bearer ${identity.token}` },
			}),
		],
	});
}

beforeEach(serve);
afterAll(() => server?.close());

async function errorDataOf(
	promise: Promise<unknown>,
): Promise<{ code?: string; automationErrorCode?: string } | undefined> {
	try {
		await promise;
		return undefined;
	} catch (error) {
		expect(error).toBeInstanceOf(TRPCClientError);
		return (error as { data?: { code?: string } }).data;
	}
}

async function codeOf(promise: Promise<unknown>): Promise<string | undefined> {
	return (await errorDataOf(promise))?.code;
}

function insertRun(
	automationId: string,
	createdAt: number,
	status: "dispatched" | "dispatch_failed" | "skipped_offline",
	scheduledFor: number | null = createdAt,
) {
	return db
		.insert(automationRuns)
		.values({ automationId, title: "run", status, createdAt, scheduledFor })
		.returning()
		.get();
}

describe("local automation API", () => {
	test("create from the new-automation form shape, then list and get it", async () => {
		const created = await api.automation.create.mutate({
			name: "Nightly review",
			prompt: "Review open PRs",
			agent: "claude",
			targetHostId: "machine-1",
			v2ProjectId: null,
			rrule: "FREQ=DAILY;BYHOUR=9;BYMINUTE=0",
			timezone: "Asia/Jakarta",
		});
		expect(created).toMatchObject({
			name: "Nightly review",
			prompt: "Review open PRs",
			ownerUserId: identity.userId,
			targetHostId: "machine-1",
			cloudWorkspaceId: null,
			timezone: "Asia/Jakarta",
		});
		expect(created.nextRunAt).toEqual(new Date("2026-11-18T02:00:00.000Z"));
		expect(typeof created.scheduleText).toBe("string");
		expect(created.scheduleText.length).toBeGreaterThan(0);

		expect(await api.automation.list.query(null)).toHaveLength(1);
		const [row] = await api.automation.list.query();
		expect(row).toMatchObject({ id: created.id, triggerCount: 1 });
		expect(row.prompt).toBeUndefined();
		expect(row.createdAt).toBeInstanceOf(Date);

		const detail = await api.automation.get.query({ id: created.id });
		expect(detail.triggers).toEqual([
			{
				id: expect.any(String),
				kind: "schedule",
				config: expect.objectContaining({ rrule: DAILY_9_WIB.rrule }),
				nextRunAt: new Date("2026-11-18T02:00:00.000Z"),
				connectionId: null,
				secretPrefix: null,
				secretRotatedAt: null,
			},
		]);
		expect(await api.automation.getPrompt.query({ id: created.id })).toEqual({
			id: created.id,
			prompt: "Review open PRs",
		});
	});

	test("the editor saves the whole draft; pause, archive and delete follow the cloud", async () => {
		const created = await api.automation.create.mutate({
			name: "Untitled",
			prompt: "",
			agent: "claude",
			triggers: [],
		});
		expect(created.nextRunAt).toBeNull();

		const saved = await api.automation.update.mutate({
			id: created.id,
			name: "Dependency check",
			prompt: "Check outdated dependencies",
			tags: ["automation", "deps"],
			reuseWorkspace: true,
			machineSize: null,
			triggers: [{ config: DAILY_9_WIB }],
		});
		expect(saved).toMatchObject({
			name: "Dependency check",
			tags: ["automation", "deps"],
			reuseWorkspace: true,
			triggerCount: 1,
		});

		const paused = await api.automation.setEnabled.mutate({
			id: created.id,
			enabled: false,
		});
		expect(paused.enabled).toBe(false);

		expect(await api.automation.archive.mutate({ id: created.id })).toEqual({
			ok: true,
		});
		expect(await api.automation.list.query()).toEqual([]);
		expect(await api.automation.list.query({ archived: true })).toHaveLength(1);
		expect(
			await codeOf(
				api.automation.setEnabled.mutate({ id: created.id, enabled: true }),
			),
		).toBe("PRECONDITION_FAILED");

		await api.automation.deleteArchived.mutate({ id: created.id });
		expect(await codeOf(api.automation.get.query({ id: created.id }))).toBe(
			"NOT_FOUND",
		);
	});

	test("prompt versions list, show and restore", async () => {
		const created = await api.automation.create.mutate({
			name: "Nightly review",
			prompt: "Review open PRs",
			agent: "claude",
			triggers: [],
		});
		const [version] = await api.automation.versions.list.query({
			automationId: created.id,
		});
		expect(version).toMatchObject({
			source: "human",
			authorName: identity.userName,
			authorImage: null,
		});
		expect(
			await api.automation.versions.getContent.query({ versionId: version.id }),
		).toMatchObject({ content: "Review open PRs" });
		// Edits within ten minutes fold into one version, so step past the window.
		clock += 11 * 60_000;
		await api.automation.setPrompt.mutate({ id: created.id, prompt: "Other" });

		const restored = await api.automation.versions.restore.mutate({
			versionId: version.id,
		});

		expect(restored.restoredFromVersionId).toBe(version.id);
		expect(
			(await api.automation.getPrompt.query({ id: created.id })).prompt,
		).toBe("Review open PRs");
	});

	test("refuses event triggers and bad input with BAD_REQUEST", async () => {
		const base = { name: "x", prompt: "y", agent: "claude" };
		expect(
			await codeOf(
				api.automation.create.mutate({
					...base,
					triggers: [{ config: { kind: "webhook" } }],
				}),
			),
		).toBe("BAD_REQUEST");
		expect(await codeOf(api.automation.create.mutate(base))).toBe(
			"BAD_REQUEST",
		);
		expect(
			await codeOf(
				api.automation.create.mutate({
					...base,
					rrule: "FREQ=DAILY",
					timezone: "Mars/Olympus",
				}),
			),
		).toBe("BAD_REQUEST");
	});

	test("run history pages newest first and filters failed and missed runs", async () => {
		const a = await api.automation.create.mutate({
			name: "A",
			prompt: "p",
			agent: "claude",
			triggers: [],
		});
		const b = await api.automation.create.mutate({
			name: "B",
			prompt: "p",
			agent: "claude",
			triggers: [],
		});
		const hour = 60 * 60_000;
		insertRun(a.id, NOW - 3 * hour, "dispatched");
		insertRun(a.id, NOW - 2 * hour, "dispatch_failed");
		const newestA = insertRun(a.id, NOW - hour, "skipped_offline");
		const onlyB = insertRun(b.id, NOW - 4 * hour, "dispatched", null);

		const first = await api.automation.listOrgRuns.query({ limit: 2 });
		expect(first.runs.map((run: { id: string }) => run.id)).toEqual([
			newestA.id,
			expect.any(String),
		]);
		expect(first.runs[0]).toMatchObject({
			automationName: "A",
			canRetry: true,
			hasPayload: false,
		});
		const second = await api.automation.listOrgRuns.query({
			limit: 2,
			cursor: first.nextCursor,
		});
		expect(second.runs.map((run: { id: string }) => run.id)).toContain(
			onlyB.id,
		);
		expect(second.nextCursor).toBeNull();

		const failed = await api.automation.listOrgRuns.query({ status: "failed" });
		expect(failed.runs.map((run: { status: string }) => run.status)).toEqual([
			"dispatch_failed",
		]);
		const missed = await api.automation.listOrgRuns.query({
			status: "missed",
			automationId: a.id,
		});
		expect(missed.runs).toHaveLength(1);

		const latest = await api.automation.latestRuns.query();
		expect(
			Object.fromEntries(
				latest.map((run: { automationId: string; status: string }) => [
					run.automationId,
					run.status,
				]),
			),
		).toEqual({ [a.id]: "skipped_offline", [b.id]: "dispatched" });

		const stats = await api.automation.orgRunStats.query();
		expect(stats).toMatchObject({ succeeded: 2, failed: 1, missed: 1 });
		expect(stats.buckets).toHaveLength(28);
		expect(stats.buckets.reduce((sum: number, n: number) => sum + n, 0)).toBe(
			4,
		);
	});

	test("validateRrule previews the next five runs", async () => {
		const preview = await api.automation.validateRrule.mutate({
			rrule: DAILY_9_WIB.rrule,
			timezone: DAILY_9_WIB.timezone,
		});
		expect(preview.nextRuns).toHaveLength(5);
		expect(preview.nextRunAt).toEqual(new Date("2026-11-18T02:00:00.000Z"));
		expect(
			await codeOf(
				api.automation.validateRrule.mutate({ rrule: "NOPE", timezone: "UTC" }),
			),
		).toBe("BAD_REQUEST");
	});

	test("runNow starts a run and refuses what the cloud refused", async () => {
		const base = { agent: "claude", triggers: [] };
		const ready = await api.automation.create.mutate({
			...base,
			name: "Ready",
			prompt: "Do it",
		});
		const empty = await api.automation.create.mutate({
			...base,
			name: "Empty",
			prompt: "",
		});

		const started = await api.automation.runNow.mutate({ id: ready.id });
		expect(started).toEqual({
			automationId: ready.id,
			runId: expect.any(String),
		});
		const [run] = (await api.automation.listOrgRuns.query({})).runs;
		expect(run).toMatchObject({
			id: started.runId,
			status: "dispatched",
			v2WorkspaceId: "workspace-1",
		});

		expect(await codeOf(api.automation.runNow.mutate({ id: ready.id }))).toBe(
			"CONFLICT",
		);
		expect(
			await errorDataOf(api.automation.runNow.mutate({ id: empty.id })),
		).toMatchObject({
			code: "PRECONDITION_FAILED",
			automationErrorCode: "no_instructions",
		});
		hostOnline = false;
		clock += 60_000;
		expect(
			await errorDataOf(api.automation.runNow.mutate({ id: ready.id })),
		).toMatchObject({
			code: "PRECONDITION_FAILED",
			automationErrorCode: "host_offline",
		});
		await api.automation.archive.mutate({ id: ready.id });
		expect(await codeOf(api.automation.runNow.mutate({ id: ready.id }))).toBe(
			"PRECONDITION_FAILED",
		);
	});
});
