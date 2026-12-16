import { Database } from "bun:sqlite";
import { describe, expect, it } from "bun:test";
import { resolve } from "node:path";
import { drizzle } from "drizzle-orm/bun-sqlite";
import { migrate } from "drizzle-orm/bun-sqlite/migrator";
import { Hono } from "hono";
import { createChatAgentBridge } from "../chat-v3";
import type { HostDb } from "../db";
import * as schema from "../db/schema";
import { projects, tagFolderSettings, workspaces } from "../db/schema";
import type { EventBus } from "../events";
import { emitProjectChanged } from "../projects/local-project-store";
import { broadcastTagFolderScope } from "../tag-folders";
import { TerminalAgentStore } from "../terminal-agents";
import { gitStatusStore } from "../trpc/router/git/utils/git-status-store";
import type { HostServiceContext } from "../types";
import {
	emitWorkspaceChanged,
	getLocalWorkspace,
	updateLocalWorkspace,
} from "../workspaces/local-workspace-store";
import {
	getWorkspaceNamingState,
	setWorkspaceNamingState,
} from "../workspaces/workspace-naming-state";
import {
	commitWorkspaceTitleJob,
	hasWorkspaceTitleJob,
	queueWorkspaceTitleJob,
} from "../workspaces/workspace-title-jobs";
import {
	applyBridgeMessages,
	type BridgeMessage,
	registerFrontDoorBridge,
} from "./front-door-bridge";

const MIGRATIONS_FOLDER = resolve(import.meta.dir, "../../drizzle");

const tick = () => new Promise((resolve) => setTimeout(resolve, 0));

function createTestDb(): HostDb {
	const db = drizzle(new Database(":memory:"), { schema });
	migrate(db, { migrationsFolder: MIGRATIONS_FOLDER });
	return db as unknown as HostDb;
}

/** Records every broadcast, with `occurredAt` left out. */
function recordingBus() {
	const sent: { method: string; payload: unknown }[] = [];
	const bus = new Proxy(
		{},
		{
			get:
				(_target, method: string) =>
				(payload: Record<string, unknown> | string) =>
					sent.push({
						method,
						payload:
							typeof payload === "object"
								? { ...payload, occurredAt: undefined }
								: payload,
					}),
		},
	) as unknown as EventBus;
	return { bus, sent };
}

function seed(db: HostDb) {
	db.insert(projects)
		.values({ id: "p1", repoPath: "/repo", name: "Repo", createdAt: 1 })
		.run();
	db.insert(workspaces)
		.values({
			id: "w1",
			projectId: "p1",
			worktreePath: "/repo",
			branch: null,
			name: "local",
			type: "local",
			createdAt: 1,
		})
		.run();
}

describe("applyBridgeMessages", () => {
	it("sends the same project and workspace events the original sends after its own write", async () => {
		const db = createTestDb();
		seed(db);
		const viaBridge = recordingBus();
		const original = recordingBus();

		const result = await applyBridgeMessages({ db, eventBus: viaBridge.bus }, [
			{ kind: "project", projectId: "p1", change: "updated" },
			{ kind: "project", projectId: "gone", change: "deleted" },
			{ kind: "workspace", workspaceId: "w1", change: "created" },
		]);

		const project = db.query.projects.findFirst().sync();
		const workspace = getLocalWorkspace(db, "w1");
		if (!project || !workspace) throw new Error("seed missing");
		emitProjectChanged(original.bus, "updated", project);
		emitProjectChanged(original.bus, "deleted", "gone");
		emitWorkspaceChanged({ db, eventBus: original.bus }, "created", workspace);
		expect(result).toEqual({ applied: 3, missing: [] });
		expect(viaBridge.sent).toEqual(original.sent);
	});

	it("gives a chat the Rust host runs the status and notification of its own chats", async () => {
		const db = createTestDb();
		seed(db);
		const { bus, sent } = recordingBus();
		const terminalAgentStore = new TerminalAgentStore();
		const chatAgents = createChatAgentBridge({
			db,
			eventBus: bus,
			terminalAgentStore,
		} as unknown as HostServiceContext);
		const sessionId = "rust:12345678-1234-4234-8234-123456789abc";
		let seq = 0;
		const send = (event: object) =>
			applyBridgeMessages({ db, eventBus: bus, chatAgents }, [
				{ kind: "chat", event: { workspaceId: "w1", ...event } } as never,
			]);
		const published = (event: object, queued = 0) =>
			send({
				type: "published",
				queued,
				envelope: {
					v: 1,
					sessionId,
					cursor: { epoch: "e", seq: ++seq },
					ts: 1,
					event,
				},
			});
		const status = (value: string) =>
			published({
				type: "session",
				session: { status: value, harness: "agy-acp" },
			});
		const lifecycle = () =>
			sent
				.filter(({ method }) => method === "broadcastAgentLifecycle")
				.map(
					({ payload }) => payload as { eventType: string; preview?: string },
				)
				.map(({ eventType, preview }) => ({ eventType, preview }));

		await send({
			type: "started",
			sessionId,
			harness: "agy-acp",
			terminalId: "t1",
			resumed: "native",
			login: null,
			pid: null,
		});
		expect(terminalAgentStore.getChat("t1")).toMatchObject({
			chatSessionId: sessionId,
			agentSessionId: "native",
		});
		await status("running");
		await published(
			{
				type: "item",
				turnId: "t",
				item: {
					id: "r",
					kind: "agent_message",
					text: "Done.",
					startedAtMs: 1,
				},
			},
			2,
		);
		expect(terminalAgentStore.getChat("t1")?.queuedPrompts).toBe(2);
		await published({
			type: "item",
			turnId: "q",
			item: {
				id: "q",
				kind: "user_message",
				clientId: "q",
				startedAtMs: 0,
				content: [],
			},
		});
		expect(terminalAgentStore.getChat("t1")?.queuedPrompts).toBeUndefined();
		await status("awaiting_input");
		await status("idle");
		expect(lifecycle()).toEqual([
			{ eventType: "Start", preview: undefined },
			{ eventType: "PermissionRequest", preview: undefined },
			{ eventType: "Stop", preview: "Done." },
		]);
		expect(
			sent.filter(({ method }) => method === "broadcastChatSessionsChanged"),
		).toHaveLength(4);
		await send({ type: "stopped", sessionId });
		expect(terminalAgentStore.getChat("t1")).toBeUndefined();
	});

	it("sends a tag folder scope as the viewer who wrote it sees it", async () => {
		const db = createTestDb();
		db.insert(tagFolderSettings)
			.values([
				{
					scope: "sessions",
					tag: "a",
					createdByUserId: "u1",
					displayName: "Mine",
					updatedAt: 1,
				},
				{
					scope: "sessions",
					tag: "b",
					createdByUserId: "u2",
					displayName: "Theirs",
					updatedAt: 1,
				},
			])
			.run();
		const viaBridge = recordingBus();
		const original = recordingBus();

		const result = await applyBridgeMessages({ db, eventBus: viaBridge.bus }, [
			{ kind: "tagFolders", scope: "sessions", userId: "u1" },
			{ kind: "tagFolders", scope: "sessions", userId: null },
		]);

		broadcastTagFolderScope(
			{ db, eventBus: original.bus, userId: "u1" },
			"sessions",
		);
		broadcastTagFolderScope({ db, eventBus: original.bus }, "sessions");
		expect(result).toEqual({ applied: 2, missing: [] });
		expect(viaBridge.sent).toEqual(original.sent);
	});

	it("reports a row it cannot find and sends nothing for it", async () => {
		const db = createTestDb();
		const { bus, sent } = recordingBus();

		const result = await applyBridgeMessages({ db, eventBus: bus }, [
			{ kind: "project", projectId: "nope", change: "updated" },
			{ kind: "workspace", workspaceId: "nope-w", change: "updated" },
		]);

		expect(result).toEqual({ applied: 0, missing: ["nope", "nope-w"] });
		expect(sent).toEqual([]);
	});

	it("marks a workspace's git status, so the next read walks the tree again", async () => {
		const workspaceId = "bridge-git-status";
		let fullReads = 0;
		const read = () =>
			gitStatusStore.read({
				workspaceId,
				baseBranch: null,
				computeFull: async () => {
					fullReads++;
					return {} as never;
				},
				computePartial: async () => {
					throw new Error("a mark asks for a full walk");
				},
			});
		gitStatusStore.attach(workspaceId);
		try {
			await read();
			await read();
			expect(fullReads).toBe(1);
			await applyBridgeMessages(
				{ db: createTestDb(), eventBus: recordingBus().bus },
				[{ kind: "gitStatus", workspaceId }],
			);
			await read();
			expect(fullReads).toBe(2);
		} finally {
			gitStatusStore.drop(workspaceId);
		}
	});
	it("cancels the naming job and waits for the rename it is committing", async () => {
		const db = createTestDb();
		const gate = Promise.withResolvers<void>();
		const order: string[] = [];
		let current: (() => boolean) | undefined;
		queueWorkspaceTitleJob(db, "w1", async (isCurrent) => {
			current = isCurrent;
			await commitWorkspaceTitleJob(db, "w1", async () => {
				await gate.promise;
				order.push("renamed");
			});
		});
		await tick();
		expect(hasWorkspaceTitleJob(db, "w1")).toBe(true);

		const applying = applyBridgeMessages({ db, eventBus: recordingBus().bus }, [
			{ kind: "cancelNaming", workspaceId: "w1" },
		]).then((result) => {
			order.push("cancelled");
			return result;
		});
		await tick();
		expect(order).toEqual([]);
		expect(current?.()).toBe(false);
		gate.resolve();

		expect(await applying).toEqual({ applied: 1, missing: [] });
		expect(order).toEqual(["renamed", "cancelled"]);
		expect(hasWorkspaceTitleJob(db, "w1")).toBe(false);
	});

	it("cancels naming with no job, for a workspace it does not know", async () => {
		const result = await applyBridgeMessages(
			{ db: createTestDb(), eventBus: recordingBus().bus },
			[{ kind: "cancelNaming", workspaceId: "nope" }],
		);
		expect(result).toEqual({ applied: 1, missing: [] });
	});

	it("snapshots the worktree around a turn the Rust host runs", async () => {
		const db = createTestDb();
		seed(db);
		const calls: unknown[] = [];
		const ctx = {
			db,
			eventBus: recordingBus().bus,
			checkpoints: {
				capture: async (chat: unknown) => {
					calls.push(["capture", chat]);
					return "abc123";
				},
				turnStarted: async (turn: unknown) => {
					calls.push(["turnStarted", turn]);
				},
				turnSettled: async (turn: unknown) => {
					calls.push(["turnSettled", turn]);
					throw new Error("git failed");
				},
			},
		};
		const send = (checkpoint: unknown, workspaceId = "w1") =>
			applyBridgeMessages(ctx, [
				{
					kind: "checkpoint",
					sessionId: "rust:1",
					workspaceId,
					checkpoint,
				} as BridgeMessage,
			]);

		expect(await send({ step: "capture" })).toEqual({
			applied: 1,
			missing: [],
			snapshot: "abc123",
		});
		await send({ step: "turnStarted", turnId: "t1", before: "abc123" });
		const anchor = { harnessSessionId: "native", itemId: "call" };
		expect(await send({ step: "turnSettled", turnId: "t1", anchor })).toEqual({
			applied: 1,
			missing: [],
		});
		expect(await send({ step: "capture" }, "gone")).toEqual({
			applied: 0,
			missing: ["gone"],
		});
		const chat = {
			cwd: getLocalWorkspace(db, "w1")?.worktreePath,
			sessionId: "rust:1",
		};
		expect(calls).toEqual([
			["capture", chat],
			["turnStarted", { ...chat, turnId: "t1", before: "abc123" }],
			["turnSettled", { ...chat, turnId: "t1", anchor }],
		]);
	});

	it("answers a memory review with the entries it changed", async () => {
		const reviewed: string[] = [];
		const result = await applyBridgeMessages(
			{
				db: createTestDb(),
				eventBus: recordingBus().bus,
				memoryReviewer: {
					reviewNow: async (sessionId) => {
						reviewed.push(sessionId);
						return 2;
					},
				},
			},
			[{ kind: "memoryReview", sessionId: "rust:1" }],
		);
		expect(result).toEqual({ applied: 1, missing: [], memoryUpdates: 2 });
		expect(reviewed).toEqual(["rust:1"]);
	});

	it("keeps the branch the user chose, as updateLocalWorkspace does", async () => {
		const db = createTestDb();
		seed(db);
		const viaBridge = createTestDb();
		seed(viaBridge);
		const state = () => ({
			prompt: "fix the login",
			attempts: 1,
			branch: "fix-login",
			agent: null,
		});
		const never = () => new Promise<void>(() => {});
		for (const target of [db, viaBridge]) {
			setWorkspaceNamingState(target, "w1", state());
			queueWorkspaceTitleJob(target, "w1", never);
		}

		updateLocalWorkspace({ db, eventBus: recordingBus().bus }, "w1", {
			branch: "feature",
		});
		const result = await applyBridgeMessages(
			{ db: viaBridge, eventBus: recordingBus().bus },
			[{ kind: "branchChosen", workspaceId: "w1" }],
		);

		expect(result).toEqual({ applied: 1, missing: [] });
		expect(getWorkspaceNamingState(viaBridge, "w1")).toEqual(
			getWorkspaceNamingState(db, "w1"),
		);
		expect(getWorkspaceNamingState(viaBridge, "w1")?.branch).toBeNull();
		expect(hasWorkspaceTitleJob(viaBridge, "w1")).toBe(false);
		expect(hasWorkspaceTitleJob(db, "w1")).toBe(false);
	});

	it("stops naming for a name the user typed, as updateLocalWorkspace does", async () => {
		const db = createTestDb();
		seed(db);
		const viaBridge = createTestDb();
		seed(viaBridge);
		const never = () => new Promise<void>(() => {});
		for (const target of [db, viaBridge]) {
			setWorkspaceNamingState(target, "w1", {
				prompt: "fix the login",
				attempts: 1,
				branch: "fix-login",
				agent: null,
			});
			queueWorkspaceTitleJob(target, "w1", never);
		}

		updateLocalWorkspace({ db, eventBus: recordingBus().bus }, "w1", {
			name: "Mine",
		});
		const result = await applyBridgeMessages(
			{ db: viaBridge, eventBus: recordingBus().bus },
			[{ kind: "nameChosen", workspaceId: "w1" }],
		);

		expect(result).toEqual({ applied: 1, missing: [] });
		expect(getWorkspaceNamingState(viaBridge, "w1")).toBeUndefined();
		expect(getWorkspaceNamingState(db, "w1")).toBeUndefined();
		expect(hasWorkspaceTitleJob(viaBridge, "w1")).toBe(false);
	});
});

describe("POST /front-door/bridge", () => {
	const app = new Hono();
	const { bus, sent } = recordingBus();
	registerFrontDoorBridge({
		app,
		db: createTestDb(),
		eventBus: bus,
		hostAuth: {
			validate: (request) =>
				request.headers.get("authorization") === "Bearer secret",
			validateToken: () => false,
		},
	});
	const post = (body: unknown, authorization?: string) =>
		app.request("/front-door/bridge", {
			method: "POST",
			headers: {
				"content-type": "application/json",
				...(authorization ? { authorization } : {}),
			},
			body: JSON.stringify(body),
		});

	it("needs the host secret", async () => {
		const response = await post({ messages: [] });
		expect(response.status).toBe(401);
	});

	it("refuses a message it does not know", async () => {
		const response = await post(
			{ messages: [{ kind: "terminal", id: "t" }] },
			"Bearer secret",
		);
		expect(response.status).toBe(400);
		expect(sent).toEqual([]);
	});

	it("refuses an oversized body", async () => {
		const response = await post(
			{
				messages: [{ kind: "gitStatus", workspaceId: "x".repeat(70 * 1024) }],
			},
			"Bearer secret",
		);
		expect(response.status).toBe(413);
	});

	it("applies the messages and says what it applied", async () => {
		const response = await post(
			{ messages: [{ kind: "project", projectId: "p9", change: "deleted" }] },
			"Bearer secret",
		);
		expect(response.status).toBe(200);
		expect(await response.json()).toEqual({ applied: 1, missing: [] });
		expect(sent.map((s) => s.method)).toEqual(["broadcastProjectChanged"]);
	});
});
