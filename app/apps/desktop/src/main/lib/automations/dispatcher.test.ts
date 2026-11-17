import { beforeEach, describe, expect, test } from "bun:test";
import { eq } from "drizzle-orm";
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
import { createAutomationDispatcher } from "./dispatcher";
import { HostCallError, type HostCaller } from "./host-caller";
import { createTestLocalDb } from "./test-db";

const NOW = new Date("2026-11-18T00:00:00.000Z");
const PROJECT_ID = "11111111-1111-4111-8111-111111111111";
const WORKSPACE_ID = "22222222-2222-4222-8222-222222222222";

type Handler = (input: Record<string, unknown>) => unknown;

function fakeHost(handlers: Record<string, Handler> = {}) {
	const calls: { procedure: string; input: Record<string, unknown> }[] = [];
	const defaults: Record<string, Handler> = {
		"workspaces.create": () => ({ workspace: { id: WORKSPACE_ID } }),
		"workspaces.createSession": () => ({ workspace: { id: WORKSPACE_ID } }),
		"agents.run": () => ({ sessionId: "terminal-1" }),
		"sessions.capabilities": () => ({ supported: true }),
		"sessions.create": () => ({
			sessionId: "chat-1",
			terminalId: "terminal-9",
		}),
		"panes.newTab": () => ({ ok: true }),
	};
	const handle = async <T>(procedure: string, input: object): Promise<T> => {
		calls.push({ procedure, input: input as Record<string, unknown> });
		const handler = handlers[procedure] ?? defaults[procedure];
		if (!handler) throw new Error(`unexpected call ${procedure}`);
		return handler(input as Record<string, unknown>) as T;
	};
	const caller: HostCaller = { query: handle, mutation: handle };
	return { caller, calls, procedures: () => calls.map((c) => c.procedure) };
}

let db: ReturnType<typeof createTestLocalDb>["db"];
let store: AutomationStore;

beforeEach(() => {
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
		now: () => NOW.getTime(),
	});
});

function dispatcherWith(
	host: HostCaller | null,
	options: { chat?: boolean } = {},
) {
	return createAutomationDispatcher({
		store,
		host: async () => host,
		machineId: () => "machine-1",
		chatEnabled: () => options.chat ?? false,
		now: () => NOW,
	});
}

function automation(
	overrides: Partial<Parameters<AutomationStore["create"]>[0]> = {},
) {
	return store.create({
		name: "Nightly review",
		prompt: "Review open PRs",
		agent: "claude",
		v2ProjectId: PROJECT_ID,
		...overrides,
	});
}

const cause = { triggerId: null, scheduledFor: NOW };
const runs = () => db.select().from(automationRuns).all();

describe("automation dispatcher", () => {
	test("creates a branch workspace in the project and starts the agent in a terminal", async () => {
		const host = fakeHost();
		const created = automation();

		const outcome = await dispatcherWith(host.caller).dispatch(created, cause);

		expect(outcome.status).toBe("dispatched");
		expect(host.procedures()).toEqual(["workspaces.create", "agents.run"]);
		expect(host.calls[0]?.input).toEqual({
			projectId: PROJECT_ID,
			name: "Nightly review",
			branch: "nightly-review-2026-11-18-00-00-00",
			tags: ["automation"],
		});
		const prompt = String(host.calls[1]?.input.prompt);
		expect(prompt).toStartWith("<automation_trigger_info>");
		expect(prompt).toContain('"scheduledFor": "2026-11-18T00:00:00.000Z"');
		expect(prompt).toEndWith("\n\nReview open PRs");
		expect(runs()[0]).toMatchObject({
			status: "dispatched",
			hostId: "machine-1",
			v2WorkspaceId: WORKSPACE_ID,
			sessionKind: "terminal",
			terminalSessionId: "terminal-1",
			dispatchedAt: NOW.getTime(),
		});
	});

	test("without a project it opens a session workspace", async () => {
		const host = fakeHost();
		await dispatcherWith(host.caller).dispatch(
			automation({ v2ProjectId: null }),
			cause,
		);
		expect(host.procedures()).toEqual([
			"workspaces.createSession",
			"agents.run",
		]);
	});

	test("with chat on, a chat-capable agent gets a chat session in a new tab", async () => {
		const host = fakeHost();
		await dispatcherWith(host.caller, { chat: true }).dispatch(
			automation(),
			cause,
		);

		expect(host.procedures()).toEqual([
			"workspaces.create",
			"sessions.capabilities",
			"sessions.create",
			"panes.newTab",
		]);
		expect(runs()[0]).toMatchObject({
			sessionKind: "chat",
			chatSessionId: "chat-1",
			terminalSessionId: "terminal-9",
		});
	});

	test("refuses an empty prompt and a stopped host without calling it", async () => {
		const host = fakeHost();
		const empty = await dispatcherWith(host.caller).dispatch(
			automation({ prompt: "  " }),
			cause,
		);
		const offline = await dispatcherWith(null).dispatch(automation(), {
			...cause,
			scheduledFor: new Date(NOW.getTime() + 60_000),
		});

		expect(empty).toMatchObject({
			status: "dispatch_failed",
			errorCode: "no_instructions",
		});
		expect(offline).toMatchObject({
			status: "skipped_offline",
			errorCode: "host_offline",
		});
		expect(host.calls).toEqual([]);
		expect(
			runs()
				.map((run) => run.status)
				.sort(),
		).toEqual(["dispatch_failed", "skipped_offline"]);
	});

	test("a second run for the same automation and time is a conflict", async () => {
		const created = automation();
		const dispatcher = dispatcherWith(fakeHost().caller);
		await dispatcher.dispatch(created, cause);
		expect(await dispatcher.dispatch(created, cause)).toEqual({
			status: "conflict",
		});
	});

	test("a pinned workspace that is gone is replaced, and the new one pinned", async () => {
		const stale = "33333333-3333-4333-8333-333333333333";
		const host = fakeHost({
			"agents.run": (input) => {
				if (input.workspaceId === stale) {
					throw new HostCallError(
						"agents.run",
						404,
						"NOT_FOUND",
						`Workspace ${stale} not found on this host`,
					);
				}
				return { sessionId: "terminal-2" };
			},
		});
		const created = automation({ v2WorkspaceId: stale, reuseWorkspace: true });

		const outcome = await dispatcherWith(host.caller).dispatch(created, cause);

		expect(outcome.status).toBe("dispatched");
		expect(host.procedures()).toEqual([
			"agents.run",
			"workspaces.create",
			"agents.run",
		]);
		expect(store.get(created.id).v2WorkspaceId).toBe(WORKSPACE_ID);
		expect(runs()[0]?.v2WorkspaceId).toBe(WORKSPACE_ID);
	});

	test("continuing a session passes the last run's terminal in the pinned workspace", async () => {
		const created = automation({
			v2WorkspaceId: WORKSPACE_ID,
			continueAgentSession: true,
		});
		db.insert(automationRuns)
			.values({
				automationId: created.id,
				title: "earlier",
				status: "dispatched",
				v2WorkspaceId: WORKSPACE_ID,
				terminalSessionId: "terminal-old",
				createdAt: NOW.getTime() - 1,
			})
			.run();
		const host = fakeHost();

		await dispatcherWith(host.caller).dispatch(created, cause);

		expect(host.calls[0]).toMatchObject({
			procedure: "agents.run",
			input: { workspaceId: WORKSPACE_ID, continueTerminalId: "terminal-old" },
		});
	});

	test("a host failure settles the run as failed with a code when it has one", async () => {
		const host = fakeHost({
			"agents.run": () => {
				throw new HostCallError(
					"agents.run",
					400,
					"BAD_REQUEST",
					"No host agent config matching nope",
				);
			},
		});
		const created = automation({ agent: "nope" });

		const outcome = await dispatcherWith(host.caller).dispatch(created, cause);

		expect(outcome).toMatchObject({
			status: "dispatch_failed",
			errorCode: "agent_not_found",
		});
		const [run] = db
			.select()
			.from(automationRuns)
			.where(eq(automationRuns.automationId, created.id))
			.all();
		expect(run).toMatchObject({
			status: "dispatch_failed",
			v2WorkspaceId: WORKSPACE_ID,
			error: "dispatch: No host agent config matching nope",
		});
	});
});
