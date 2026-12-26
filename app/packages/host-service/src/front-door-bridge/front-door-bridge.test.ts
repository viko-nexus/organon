import { Database } from "bun:sqlite";
import { describe, expect, it } from "bun:test";
import {
	mkdirSync,
	mkdtempSync,
	readFileSync,
	rmSync,
	writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { eq } from "drizzle-orm";
import { drizzle } from "drizzle-orm/bun-sqlite";
import { migrate } from "drizzle-orm/bun-sqlite/migrator";
import { Hono } from "hono";
import { createChatAgentBridge } from "../chat-v3";
import type { HostDb } from "../db";
import * as schema from "../db/schema";
import { projects, tagFolderSettings, workspaces } from "../db/schema";
import { EventBus, type GitWatcher } from "../events";
import { portManager } from "../ports/port-manager";
import { emitProjectChanged } from "../projects/local-project-store";
import type { WorkspaceFilesystemManager } from "../runtime/filesystem";
import { broadcastTagFolderScope } from "../tag-folders";
import { TerminalAgentStore } from "../terminal-agents";
import { gitStatusStore } from "../trpc/router/git/utils/git-status-store";
import {
	claimWorkspaceDestroy,
	claimWorkspaceRestore,
	destroyWorkspace,
	holdsWorkspaceDestroy,
	releaseWorkspaceDestroy,
} from "../trpc/router/workspace-cleanup";
import type { HostServiceContext } from "../types";
import {
	archiveLocalWorkspace,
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
	bodySchema,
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

	describe("a chat the Rust host runs", () => {
		const RUST_CHAT = "rust:12345678-1234-4234-8234-123456789abc";
		const task = {
			id: "a",
			kind: "process",
			name: "dev",
			canStop: true,
			startedAtMs: 1,
			detail: "Serving",
			parentId: "b",
		};

		function setup(rustChatBindings = false) {
			const db = createTestDb();
			seed(db);
			const { bus, sent } = recordingBus();
			const store = new TerminalAgentStore();
			const ctx = {
				db,
				eventBus: bus,
				terminalAgentStore: store,
			} as unknown as HostServiceContext;
			const nodeChats = createChatAgentBridge(ctx);
			const app = new Hono();
			registerFrontDoorBridge({
				app,
				db,
				eventBus: bus,
				hostAuth: { validate: async () => true } as never,
				chats: { ctx, nodeChats, rustChatBindings },
			});
			/** A message as `chat_report.rs` sends it. Returns what it broadcasts. */
			const show = async (chat: object | null, more: object = {}) => {
				sent.length = 0;
				const terminal = {
					id: "t1",
					chat: chat && {
						sessionId: RUST_CHAT,
						agentId: "agy",
						agentSessionId: "native",
						pid: null,
						eventType: "Start",
						at: 5,
						queuedPrompts: 0,
						backgroundTasks: [],
						...chat,
					},
					login: null,
					lifecycle: null,
					...more,
				};
				const event = { workspaceId: "w1", listingChanged: true, terminal };
				const response = await app.request("/front-door/bridge", {
					method: "POST",
					body: JSON.stringify({ messages: [{ kind: "chat", event }] }),
				});
				expect(response.status).toBe(200);
				return sent.map(({ method }) => method);
			};
			const startNodeChat = (harness = "claude-acp") =>
				nodeChats.started({
					sessionId: "node-chat",
					scopeId: "w1",
					harness,
					cwd: "",
					terminalId: "t1",
				});
			const shown = () => store.getChat("t1");
			return { nodeChats, sent, show, shown, startNodeChat, store };
		}

		it("keeps only this process's copy when the Rust host writes its own (7-11b)", async () => {
			const { show, shown, store } = setup(true);
			// As `handTerminalsToRust` patches the store and the port manager.
			const forwarded: string[] = [];
			store.recordChatEvent = () => forwarded.push("recordChatEvent");
			store.updateChat = () => forwarded.push("updateChat");
			store.endChat = () => forwarded.push("endChat");
			const { upsertSession, unregisterSession } = portManager;
			portManager.upsertSession = () => forwarded.push("portsUpsert");
			portManager.unregisterSession = () => forwarded.push("portsUnregister");
			try {
				await show({ queuedPrompts: 2 }, { started: true });
				expect(shown()).toMatchObject({
					chatSessionId: RUST_CHAT,
					lastEventType: "Start",
					queuedPrompts: 2,
				});
				await show(null);
				expect(shown()).toBeUndefined();
				expect(forwarded).toEqual([]);
			} finally {
				portManager.upsertSession = upsertSession;
				portManager.unregisterSession = unregisterSession;
			}
		});

		it("writes the Rust host's copy again when a chat of this process gives the terminal back (7-11b)", async () => {
			const { nodeChats, show, shown, startNodeChat, store } = setup(true);
			// As `handTerminalsToRust` patches them: this process's copy, then the Rust host's.
			const forwarded: string[] = [];
			for (const name of [
				"recordChatEvent",
				"updateChat",
				"endChat",
			] as const) {
				const own = TerminalAgentStore.prototype[name].bind(store) as (
					...args: unknown[]
				) => void;
				store[name] = ((...args: unknown[]) => {
					forwarded.push(name);
					own(...args);
				}) as never;
			}
			const { upsertSession, unregisterSession } = portManager;
			portManager.upsertSession = () => forwarded.push("portsUpsert");
			portManager.unregisterSession = () => forwarded.push("portsUnregister");
			try {
				await show({}, { started: true });
				startNodeChat();
				await show({ queuedPrompts: 1 });
				expect(shown()?.chatSessionId).toBe("node-chat");
				forwarded.length = 0;
				nodeChats.stopped("node-chat");
				expect(shown()?.chatSessionId).toBe(RUST_CHAT);
				expect(forwarded).toEqual(
					expect.arrayContaining([
						"portsUpsert",
						"recordChatEvent",
						"updateChat",
					]),
				);
				expect(forwarded.lastIndexOf("endChat")).toBeLessThan(
					forwarded.indexOf("recordChatEvent"),
				);
			} finally {
				portManager.upsertSession = upsertSession;
				portManager.unregisterSession = unregisterSession;
			}
		});

		it("is listed in its terminal, with the notification it asks for", async () => {
			const { sent, show, shown } = setup();
			expect(await show({}, { started: true })).toEqual([
				"broadcastAgentBindingsChanged",
				"broadcastChatSessionsChanged",
			]);
			expect(shown()).toMatchObject({
				chatSessionId: RUST_CHAT,
				agentId: "agy",
				agentSessionId: "native",
				lastEventType: "Start",
				lastEventAt: 5,
			});
			await show({ queuedPrompts: 2, backgroundTasks: [task] });
			expect(shown()).toMatchObject({
				queuedPrompts: 2,
				backgroundTasks: [task],
			});
			const lifecycle = { eventType: "Stop", preview: "Done." };
			expect(await show({ eventType: "Stop", at: 9 }, { lifecycle })).toContain(
				"broadcastAgentLifecycle",
			);
			expect(sent[0]?.payload).toMatchObject({
				...lifecycle,
				workspaceId: "w1",
				terminalId: "t1",
				agent: { agentId: "agy", sessionId: "native" },
			});
			expect(shown()).toMatchObject({ lastEventType: "Stop" });
			expect(shown()?.queuedPrompts).toBeUndefined();
			await show(null);
			expect(shown()).toBeUndefined();
		});

		it("keeps the account of its login, also after another chat had its terminal", async () => {
			const { nodeChats, show, shown, startNodeChat } = setup();
			const login = { agent: "claude", profile: "", apiKey: true };
			await show({ agentId: "claude" }, { started: true, login });
			await tick();
			expect(shown()?.account?.credentialKind).toBe("api_key");
			startNodeChat("codex-acp");
			expect(shown()?.account).toBeUndefined();
			nodeChats.stopped("node-chat");
			await tick();
			expect(shown()).toMatchObject({
				chatSessionId: RUST_CHAT,
				account: { credentialKind: "api_key" },
			});
		});

		it("takes the account the Rust host captured instead of capturing it (7-11c-3)", async () => {
			const { show, shown } = setup(true);
			const login = { agent: "claude", profile: "/nowhere", apiKey: false };
			const account = {
				agent: "claude",
				selection: null,
				credentialKind: "subscription",
				identity: "hash",
				email: "rust@example.com",
				directory: "/nowhere",
			} as const;
			await show({ agentId: "claude" }, { started: true, login, account });
			expect(shown()?.account).toEqual(account);
			await show(null);
			// An API key this process would capture as an account: the Rust host's null wins.
			const apiLogin = { ...login, apiKey: true };
			await show(
				{ agentId: "claude" },
				{ started: true, login: apiLogin, account: null },
			);
			await tick();
			expect(shown()?.account).toBeUndefined();
			await show(null);
			await show({ agentId: "claude" }, { started: true, login: apiLogin });
			await tick();
			expect(shown()?.account?.credentialKind).toBe("api_key");
		});

		it("gives the terminal to the newest chat of either host, and back when that one ends", async () => {
			const { nodeChats, show, shown, startNodeChat } = setup();
			startNodeChat();
			await show({}, { started: true });
			expect(shown()?.chatSessionId).toBe(RUST_CHAT);
			await show(null);
			expect(shown()?.chatSessionId).toBe("node-chat");

			await show({}, { started: true });
			startNodeChat();
			await show({ queuedPrompts: 1 });
			expect(shown()?.chatSessionId).toBe("node-chat");
			nodeChats.stopped("node-chat");
			expect(shown()).toMatchObject({
				chatSessionId: RUST_CHAT,
				queuedPrompts: 1,
			});

			startNodeChat();
			await show(null);
			expect(shown()?.chatSessionId).toBe("node-chat");
			nodeChats.stopped("node-chat");
			expect(shown()).toBeUndefined();
		});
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

	it("hands a change the Rust host saw to this process's git listeners", async () => {
		const seen: object[] = [];
		const gitWatcher = { report: (event: object) => void seen.push(event) };
		await applyBridgeMessages(
			{ db: createTestDb(), eventBus: recordingBus().bus, gitWatcher },
			[
				{ kind: "gitChanged", workspaceId: "w1", paths: ["a/b.ts"] },
				{ kind: "gitChanged", workspaceId: "w1" },
			],
		);
		expect(seen).toEqual([
			{ workspaceId: "w1", paths: ["a/b.ts"] },
			{ workspaceId: "w1" },
		]);
	});

	it("skips the socket copy of what the Rust host already sent clients, keeping listeners", async () => {
		// Past the activity throttle from the row's creation.
		const later = Date.now() + 3_600_000;
		const run = async (published: boolean) => {
			const db = createTestDb();
			seed(db);
			const relayed: string[] = [];
			const heard: string[] = [];
			const gitListeners: ((event: { workspaceId: string }) => void)[] = [];
			const gitWatcher = {
				onChanged: (listener: (event: { workspaceId: string }) => void) => {
					gitListeners.push(listener);
					return () => {};
				},
				report: (event: { workspaceId: string }) => {
					for (const listener of gitListeners) listener(event);
				},
			};
			const eventBus = new EventBus({
				db,
				filesystem: {
					resolveWorkspaceRoot: () => "/tmp/missing-workspace",
				} as unknown as WorkspaceFilesystemManager,
				gitWatcher: gitWatcher as unknown as GitWatcher,
				relay: (message) => relayed.push(message.type),
			});
			eventBus.start();
			gitWatcher.onChanged((event) => heard.push(`git ${event.workspaceId}`));
			eventBus.onTerminalLifecycle((event) =>
				heard.push(`terminal ${event.terminalId}`),
			);
			const chats = {
				ctx: { db, eventBus } as unknown as HostServiceContext,
				nodeChats: {} as never,
			};
			const port = {
				port: 3000,
				pid: 1,
				processName: "node",
				terminalId: "t1",
				workspaceId: "w1",
				detectedAt: 1,
				address: "127.0.0.1",
			};
			await applyBridgeMessages(
				{ db, eventBus, gitWatcher, chats },
				[
					{ kind: "gitChanged", workspaceId: "w1" },
					{
						kind: "agentLifecycle",
						event: {
							workspaceId: "w1",
							eventType: "Stop",
							terminalId: "t1",
							occurredAt: later,
						},
					},
					{ kind: "agentBindingsChanged", workspaceId: "w1", occurredAt: 5 },
					{
						kind: "terminalLifecycle",
						event: {
							workspaceId: "w1",
							terminalId: "t1",
							eventType: "exit",
							exitCode: 0,
							signal: 0,
							occurredAt: 5,
						},
					},
					{ kind: "portChanged", eventType: "remove", port },
					{ kind: "chat", event: { workspaceId: "w1", listingChanged: true } },
				] as BridgeMessage[],
				published,
			);
			// The activity touch that `fanOutAgentLifecycle` makes still runs.
			const touched = db
				.select({ at: workspaces.lastActivityAt })
				.from(workspaces)
				.where(eq(workspaces.id, "w1"))
				.get();
			eventBus.close();
			return { relayed, heard, touched: touched?.at };
		};

		const sent = await run(true);
		expect(sent.relayed).toEqual(["workspace:changed"]);
		expect(sent.heard).toEqual(["git w1", "terminal t1"]);
		expect(sent.touched).toBe(later);

		const notSent = await run(false);
		expect(notSent.relayed).toEqual([
			"git:changed",
			"agent:lifecycle",
			"workspace:changed",
			"agent:bindings-changed",
			"terminal:lifecycle",
			"port:changed",
			"chat:sessions-changed",
		]);
		expect(notSent.heard).toEqual(sent.heard);
	});

	it("leaves the activity of the Rust host's own agents to it when it stamps them (7-11a)", async () => {
		const db = createTestDb();
		seed(db);
		const before = db
			.select({ at: workspaces.lastActivityAt })
			.from(workspaces)
			.where(eq(workspaces.id, "w1"))
			.get()?.at;
		const relayed: string[] = [];
		const eventBus = new EventBus({
			db,
			filesystem: {
				resolveWorkspaceRoot: () => "/tmp/missing-workspace",
			} as unknown as WorkspaceFilesystemManager,
			gitWatcher: { onChanged: () => () => {} } as unknown as GitWatcher,
			relay: (message) => relayed.push(message.type),
		});
		eventBus.start();
		await applyBridgeMessages(
			{
				db,
				eventBus,
				chats: {
					ctx: { db, eventBus } as unknown as HostServiceContext,
					nodeChats: {} as never,
					rustActivity: true,
				},
			},
			[
				{
					kind: "agentLifecycle",
					event: {
						workspaceId: "w1",
						eventType: "Stop",
						terminalId: "t1",
						occurredAt: Date.now() + 3_600_000,
					},
				},
			] as BridgeMessage[],
			false,
		);
		const after = db
			.select({ at: workspaces.lastActivityAt })
			.from(workspaces)
			.where(eq(workspaces.id, "w1"))
			.get()?.at;
		eventBus.close();
		expect(after).toBe(before);
		expect(relayed).toEqual(["agent:lifecycle"]);
	});

	it("takes every message the Rust host tells clients of and broadcasts what it does", async () => {
		const fixture = JSON.parse(
			readFileSync(
				resolve(
					import.meta.dir,
					"../../../../../app-rs/crates/host/tests/fixtures/client_events.json",
				),
				"utf8",
			),
		) as { messages: unknown[]; events: Record<string, unknown>[] };
		// What the Rust host already sent clients must be a batch this process takes.
		const parsed = bodySchema.safeParse({ messages: fixture.messages });
		expect(parsed.error).toBeUndefined();
		const db = createTestDb();
		seed(db);
		const worktree = mkdtempSync(join(tmpdir(), "bridge-ports-"));
		mkdirSync(join(worktree, ".organon"));
		writeFileSync(
			join(worktree, ".organon", "ports.json"),
			JSON.stringify({ ports: [{ port: 3000, label: "web" }] }),
		);
		const relayed: string[] = [];
		const gitListeners: ((event: { workspaceId: string }) => void)[] = [];
		const gitWatcher = {
			onChanged: (listener: (event: { workspaceId: string }) => void) => {
				gitListeners.push(listener);
				return () => {};
			},
			report: (event: { workspaceId: string }) => {
				for (const listener of gitListeners) listener(event);
			},
		};
		const stamped = new Set(
			fixture.events
				.map((event, index) => (event.occurredAt === null ? index : -1))
				.filter((index) => index >= 0),
		);
		const eventBus = new EventBus({
			db,
			filesystem: {
				resolveWorkspaceRoot: () => worktree,
			} as unknown as WorkspaceFilesystemManager,
			gitWatcher: gitWatcher as unknown as GitWatcher,
			relay: (message) => {
				// The activity touch is this process's own event, not one the Rust host sends.
				if (message.type === "workspace:changed") return;
				const at = relayed.length;
				relayed.push(
					JSON.stringify(
						stamped.has(at) ? { ...message, occurredAt: null } : message,
					),
				);
			},
		});
		eventBus.start();
		try {
			await applyBridgeMessages(
				{
					db,
					eventBus,
					gitWatcher,
					chats: {
						ctx: { db, eventBus } as unknown as HostServiceContext,
						nodeChats: {} as never,
					},
				},
				parsed.data?.messages ?? [],
			);
		} finally {
			eventBus.close();
			rmSync(worktree, { recursive: true, force: true });
		}
		expect(relayed).toEqual(
			fixture.events.map((event) => JSON.stringify(event)),
		);
	});

	it("skips the socket copy of the snapshots the Rust host already sent, keeping listeners", async () => {
		const fixture = JSON.parse(
			readFileSync(
				resolve(
					import.meta.dir,
					"../../../../../app-rs/crates/host/tests/fixtures/snapshot_events.json",
				),
				"utf8",
			),
		) as { sql: string; messages: unknown[]; events: unknown[] };
		const parsed = bodySchema.safeParse({ messages: fixture.messages });
		expect(parsed.error).toBeUndefined();
		const run = async (published: boolean) => {
			const db = createTestDb();
			(db as unknown as { $client: Database }).$client.exec(fixture.sql);
			const relayed: string[] = [];
			const heard: string[] = [];
			const eventBus = new EventBus({
				db,
				filesystem: {} as unknown as WorkspaceFilesystemManager,
				gitWatcher: { onChanged: () => () => {} } as unknown as GitWatcher,
				relay: (message) =>
					relayed.push(JSON.stringify({ ...message, occurredAt: null })),
			});
			eventBus.onWorkspaceChanged((event) =>
				heard.push(`${event.eventType} ${event.workspaceId}`),
			);
			const result = await applyBridgeMessages(
				{ db, eventBus },
				parsed.data?.messages ?? [],
				published,
			);
			return { relayed, heard, missing: result.missing };
		};

		const sent = await run(true);
		expect(sent.relayed).toEqual([]);
		expect(sent.heard).toEqual(["created w1", "deleted w2"]);
		expect(sent.missing).toEqual(["gone", "w3"]);

		// What this process sends without the Rust host is what the Rust host sends.
		const notSent = await run(false);
		expect(notSent.relayed).toEqual(
			fixture.events.map((event) => JSON.stringify(event)),
		);
		expect(notSent.heard).toEqual(sent.heard);
		expect(notSent.missing).toEqual(sent.missing);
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

	it("runs what archiveLocalWorkspace runs after its write, for a workspace deleted", async () => {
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
		const original = recordingBus();
		const bridged = recordingBus();

		archiveLocalWorkspace({ db, eventBus: original.bus }, "w1", "deleted");
		viaBridge
			.update(workspaces)
			.set({ archivedAt: 1, archiveReason: "deleted" })
			.where(eq(workspaces.id, "w1"))
			.run();
		const result = await applyBridgeMessages(
			{ db: viaBridge, eventBus: bridged.bus },
			[{ kind: "workspace", workspaceId: "w1", change: "deleted" }],
		);

		expect(result).toEqual({ applied: 1, missing: [] });
		expect(bridged.sent).toEqual(original.sent);
		expect(bridged.sent).toEqual([
			{
				method: "broadcastWorkspaceChanged",
				payload: {
					workspaceId: "w1",
					eventType: "deleted",
					workspace: null,
					occurredAt: undefined,
				},
			},
		]);
		expect(getWorkspaceNamingState(viaBridge, "w1")).toBeUndefined();
		expect(hasWorkspaceTitleJob(viaBridge, "w1")).toBe(false);
	});
	it("does not drop a live workspace from the lists", async () => {
		const db = createTestDb();
		seed(db);
		const { bus, sent } = recordingBus();
		const result = await applyBridgeMessages({ db, eventBus: bus }, [
			{ kind: "workspace", workspaceId: "w1", change: "deleted" },
			{ kind: "workspace", workspaceId: "gone", change: "deleted" },
		]);
		expect(result).toEqual({ applied: 1, missing: ["w1"] });
		expect(sent.map(({ payload }) => payload)).toEqual([
			{
				workspaceId: "gone",
				eventType: "deleted",
				workspace: null,
				occurredAt: undefined,
			},
		]);
	});
});

describe("a terminal the Rust host runs", () => {
	function setup() {
		const db = createTestDb();
		seed(db);
		const { bus, sent } = recordingBus();
		const store = new TerminalAgentStore();
		const ctx = {
			db,
			eventBus: bus,
			terminalAgentStore: store,
		} as unknown as HostServiceContext;
		const chats = { ctx, nodeChats: createChatAgentBridge(ctx) };
		const apply = (messages: BridgeMessage[]) =>
			applyBridgeMessages({ db, eventBus: bus, chats }, messages);
		return { apply, sent, store };
	}
	const binding = (terminalId: string) => ({
		terminalId,
		workspaceId: "w1",
		agentId: "claude",
		startedAt: 1,
		lastEventAt: 2,
		lastEventType: "Start",
	});

	it("keeps this store's copy of the workspace's agents", async () => {
		const { apply, store } = setup();
		const changes: string[] = [];
		store.on("change", (workspaceId: string) => changes.push(workspaceId));
		await apply([
			{
				kind: "agentBindings",
				workspaceId: "w1",
				bindings: [binding("t1"), binding("t2")],
			},
		]);
		expect(store.get("t2")?.agentId).toBe("claude");
		await apply([
			{ kind: "agentBindings", workspaceId: "w1", bindings: [binding("t1")] },
		]);
		expect(store.get("t1")?.lastEventType).toBe("Start");
		expect(store.get("t2")).toBeUndefined();
		expect(changes).toEqual(["w1", "w1"]);
	});

	it("sends the events the original sends for its own terminals", async () => {
		const { apply, sent } = setup();
		const result = await apply([
			{
				kind: "agentLifecycle",
				event: {
					workspaceId: "w1",
					eventType: "Stop",
					terminalId: "t1",
					agent: { agentId: "claude", sessionId: "s1" },
					occurredAt: 5,
				},
			},
			{ kind: "agentBindingsChanged", workspaceId: "w1", occurredAt: 6 },
			{
				kind: "terminalLifecycle",
				event: {
					workspaceId: "w1",
					terminalId: "t1",
					eventType: "exit",
					exitCode: 0,
					signal: 0,
					occurredAt: 7,
				},
			},
			{
				kind: "portChanged",
				eventType: "remove",
				port: {
					port: 3000,
					pid: 1,
					processName: "node",
					terminalId: "t1",
					workspaceId: "w1",
					detectedAt: 1,
					address: "127.0.0.1",
				},
			},
		]);
		expect(result).toEqual({ applied: 4, missing: [] });
		const methods = sent.map(({ method }) => method);
		expect(methods).toContain("broadcastAgentLifecycle");
		expect(methods).toContain("broadcastAgentBindingsChanged");
		expect(methods).toContain("broadcastTerminalLifecycle");
		expect(methods).toContain("broadcastPortChanged");
	});
});

describe("what a create the Rust host runs asks for", () => {
	it("starts naming once, for a live workspace only", async () => {
		const db = createTestDb();
		seed(db);
		const { bus } = recordingBus();
		db.insert(workspaces)
			.values([
				{
					id: "w-name",
					projectId: "p1",
					worktreePath: "/repo/w",
					branch: "calm-otter",
					name: "Fix login",
					type: "worktree",
					createdAt: 1,
				},
				{
					id: "w-archived",
					projectId: "p1",
					worktreePath: "/repo/a",
					branch: "a",
					name: "a",
					type: "worktree",
					createdAt: 1,
					archivedAt: 2,
				},
			])
			.run();
		// The job runs against a database without the row, so it names nothing here.
		const jobCtx = { db: createTestDb() } as unknown as HostServiceContext;
		const chats = { ctx: jobCtx, nodeChats: createChatAgentBridge(jobCtx) };
		const start = (workspaceId: string, prompt: string, scheduled = true) =>
			applyBridgeMessages(
				{ db, eventBus: bus, ...(scheduled ? { chats } : {}) },
				[
					{
						kind: "startNaming",
						workspaceId,
						prompt,
						branch: "calm-otter",
						agent: null,
					},
				],
			);
		const state = (prompt: string) => ({
			prompt,
			attempts: 0,
			branch: "calm-otter",
			agent: null,
		});

		// Nothing scheduled without the chat runtime: a retry sets it again.
		await start("w-name", "first", false);
		expect(getWorkspaceNamingState(db, "w-name")).toEqual(state("first"));
		expect(await start("w-name", "fix the login")).toEqual({
			applied: 1,
			missing: [],
		});
		expect(getWorkspaceNamingState(db, "w-name")).toEqual(
			state("fix the login"),
		);
		setWorkspaceNamingState(db, "w-name", null);
		expect(await start("w-name", "again")).toEqual({ applied: 1, missing: [] });
		expect(getWorkspaceNamingState(db, "w-name")).toBeUndefined();
		expect(await start("w-archived", "x")).toEqual({
			applied: 0,
			missing: ["w-archived"],
		});
		expect(await start("w-gone", "x")).toEqual({
			applied: 0,
			missing: ["w-gone"],
		});
	});

	it("tells a create settled once, though the message comes again", async () => {
		const { bus, sent } = recordingBus();
		const event = {
			workspaceId: "w-settle",
			ok: true,
			canonicalWorkspaceId: "w-settle",
			projectId: "p1",
			terminals: [{ terminalId: "t1", label: "Setup" }],
			agents: [
				{
					ok: true as const,
					kind: "terminal" as const,
					sessionId: "t2",
					label: "Claude",
					chatSessionId: "c1",
					chatAgentId: "claude",
				},
				{ ok: false as const, error: "no agent" },
			],
			alreadyExists: false,
			occurredAt: 7,
		};
		const settle = (occurredAt: number) =>
			applyBridgeMessages({ db: createTestDb(), eventBus: bus }, [
				{ kind: "createSettled", event: { ...event, occurredAt } },
			]);
		expect(await settle(7)).toEqual({ applied: 1, missing: [] });
		expect(await settle(7)).toEqual({ applied: 1, missing: [] });
		expect(sent).toEqual([
			{
				method: "broadcastWorkspaceCreateSettled",
				payload: { ...event, occurredAt: undefined },
			},
		]);
		await settle(8);
		expect(sent).toHaveLength(2);
		// The Rust host told the clients itself.
		await applyBridgeMessages(
			{ db: createTestDb(), eventBus: bus },
			[{ kind: "createSettled", event: { ...event, occurredAt: 9 } }],
			true,
		);
		expect(sent).toHaveLength(2);
	});
});

describe("POST /front-door/workspace-create", () => {
	function setup(withChats = true) {
		let lookups = 0;
		const db = {
			query: {
				workspaces: {
					findFirst: () => ({
						sync: () => {
							lookups++;
							return undefined;
						},
					}),
				},
			},
		};
		const ctx = { db } as unknown as HostServiceContext;
		const app = new Hono();
		registerFrontDoorBridge({
			app,
			db: createTestDb(),
			eventBus: recordingBus().bus,
			hostAuth: {
				validate: (request) =>
					request.headers.get("authorization") === "Bearer secret",
				validateToken: () => false,
			},
			...(withChats
				? { chats: { ctx, nodeChats: createChatAgentBridge(ctx) } }
				: {}),
		});
		const call = async (body: unknown, authorization = "Bearer secret") => {
			const response = await app.request("/front-door/workspace-create", {
				method: "POST",
				headers: { authorization },
				body: JSON.stringify(body),
			});
			return { status: response.status, body: await response.json() };
		};
		return { call, lookups: () => lookups };
	}

	const launch = {
		action: "launchAgents",
		workspaceId: "w-gone",
		launchId: "l1",
		launches: [{ agent: "claude", prompt: "hi", surface: "chat" }],
	};

	it("needs the host secret, a valid body and the agent runtime", async () => {
		const { call, lookups } = setup();
		expect((await call(launch, "Bearer wrong")).status).toBe(401);
		expect(
			(await call({ ...launch, launches: [{ agent: "claude", prompt: "" }] }))
				.status,
		).toBe(400);
		expect((await setup(false).call(launch)).status).toBe(503);
		expect(lookups()).toBe(0);
	});

	it("launches once per launch id and answers each launch's result", async () => {
		const { call, lookups } = setup();
		const first = await call(launch);
		expect(first.status).toBe(200);
		const agents = [
			{
				ok: false,
				error:
					"Workspace w-gone not found on this host — it may have been deleted.",
			},
		];
		expect(first.body).toEqual({ result: { data: { agents } } });
		expect((await call(launch)).body).toEqual(first.body);
		expect(lookups()).toBe(1);
		await call({ ...launch, launchId: "l2" });
		expect(lookups()).toBe(2);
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
				messages: [{ kind: "gitStatus", workspaceId: "x".repeat(1100 * 1024) }],
			},
			"Bearer secret",
		);
		expect(response.status).toBe(413);
	});

	it("answers the account a session runs on, as a tRPC call", async () => {
		const response = await app.request("/front-door/session-account", {
			method: "POST",
			headers: { authorization: "Bearer secret" },
			body: JSON.stringify({ agentId: "claude", profile: "", apiKey: true }),
		});
		expect(await response.json()).toEqual({
			result: {
				data: {
					agent: "claude",
					selection: null,
					credentialKind: "api_key",
					identity: "api-env",
				},
			},
		});
		const refused = await app.request("/front-door/session-account", {
			method: "POST",
			body: "{}",
		});
		expect(refused.status).toBe(401);
	});

	it("passes on a session resumed into another terminal", async () => {
		sent.length = 0;
		const event = {
			workspaceId: "w1",
			terminalId: "t1",
			eventType: "resumed",
			resumedTerminalId: "t2",
			label: "Claude",
			occurredAt: 7,
		};
		const response = await post(
			{ messages: [{ kind: "terminalLifecycle", event }] },
			"Bearer secret",
		);
		expect(response.status).toBe(200);
		expect(sent).toEqual([
			{
				method: "broadcastTerminalLifecycle",
				payload: { ...event, occurredAt: undefined },
			},
		]);
		sent.length = 0;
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

describe("POST /front-door/workspace-delete", () => {
	function setup(closeChats?: (scopeId: string) => Promise<void>) {
		const app = new Hono();
		const ctx = { runtime: { closeChats } } as unknown as HostServiceContext;
		registerFrontDoorBridge({
			app,
			db: createTestDb(),
			eventBus: recordingBus().bus,
			hostAuth: {
				validate: (request) =>
					request.headers.get("authorization") === "Bearer secret",
				validateToken: () => false,
			},
			chats: { ctx, nodeChats: createChatAgentBridge(ctx) },
		});
		return async (body: unknown, authorization = "Bearer secret") => {
			const response = await app.request("/front-door/workspace-delete", {
				method: "POST",
				headers: { authorization },
				body: JSON.stringify(body),
			});
			const answer = (await response.json()) as {
				result: { data: Record<string, unknown> };
			};
			return { status: response.status, body: answer };
		};
	}

	it("needs the host secret and a known action", async () => {
		const call = setup();
		const claim = { action: "claim", workspaceId: "w-auth", claim: "c" };
		expect((await call(claim, "Bearer wrong")).status).toBe(401);
		expect(await claimWorkspaceRestore("w-auth")).not.toBeNull();
		expect((await call({ action: "drop", workspaceId: "w" })).status).toBe(400);
	});

	it("holds the same guard as a delete or restore run here", async () => {
		const call = setup();
		const claim = { action: "claim", workspaceId: "w-lock", claim: "c1" };
		expect((await call(claim)).body).toEqual({
			result: { data: { claimed: true } },
		});
		expect((await call(claim)).body.result.data).toEqual({ claimed: true });
		const check = { action: "check", workspaceId: "w-lock", claim: "c1" };
		expect((await call(check)).body.result.data).toEqual({ held: true });

		expect((await call({ ...claim, claim: "c2" })).body).toEqual({
			result: { data: { claimed: false, busy: "delete" } },
		});
		expect((await call({ ...check, claim: "c2" })).body.result.data).toEqual({
			held: false,
		});
		expect(await claimWorkspaceRestore("w-lock")).toBeNull();
		await expect(
			destroyWorkspace({} as HostServiceContext, {
				workspaceId: "w-lock",
				deleteBranch: false,
				force: false,
				teardownMode: "skip",
			}),
		).rejects.toMatchObject({
			code: "CONFLICT",
			message: "Deletion already in progress for this workspace",
		});

		const release = { action: "release", workspaceId: "w-lock", claim: "c1" };
		expect(
			(await call({ ...release, claim: "other" })).body.result.data,
		).toEqual({ released: false });
		expect((await call(release)).body.result.data).toEqual({ released: true });
		expect((await call(check)).body.result.data).toEqual({ held: false });
		const restore = await claimWorkspaceRestore("w-lock");
		expect(restore).not.toBeNull();
		restore?.();
	});

	it("is refused while a restore runs here", async () => {
		const call = setup();
		const release = await claimWorkspaceRestore("w-restore");
		const claim = { action: "claim", workspaceId: "w-restore", claim: "c" };
		expect((await call(claim)).body).toEqual({
			result: { data: { claimed: false, busy: "restore" } },
		});
		release?.();
		expect((await call(claim)).body.result.data).toEqual({ claimed: true });
		await call({ ...claim, action: "release" });
	});

	it("claims a restore the Rust host runs as a restore run here", async () => {
		const call = setup();
		const claim = {
			action: "claim",
			workspaceId: "w-rust-restore",
			claim: "r",
			kind: "restore",
		};
		expect((await call(claim)).body.result.data).toEqual({ claimed: true });
		expect((await call(claim)).body.result.data).toEqual({ claimed: true });
		expect(
			(await call({ ...claim, claim: "d", kind: "delete" })).body.result.data,
		).toEqual({ claimed: false, busy: "restore" });
		expect(await claimWorkspaceRestore("w-rust-restore")).toBeNull();
		await expect(
			destroyWorkspace({} as HostServiceContext, {
				workspaceId: "w-rust-restore",
				deleteBranch: false,
				force: false,
				teardownMode: "skip",
			}),
		).rejects.toMatchObject({
			code: "CONFLICT",
			message: "This workspace is being restored",
		});
		const release = { ...claim, action: "release" };
		expect((await call(release)).body.result.data).toEqual({ released: true });
		const restore = await claimWorkspaceRestore("w-rust-restore");
		expect(restore).not.toBeNull();
		restore?.();
	});

	it("lets a claim that is never released lapse, and only that claim", async () => {
		expect(claimWorkspaceDestroy("w-lapse", "a", 1)).toEqual({ claimed: true });
		expect(await claimWorkspaceRestore("w-lapse")).toBeNull();
		await new Promise((resolve) => setTimeout(resolve, 10));
		expect(releaseWorkspaceDestroy("w-lapse", "a")).toBe(false);
		const restore = await claimWorkspaceRestore("w-lapse");
		expect(restore).not.toBeNull();
		restore?.();

		expect(claimWorkspaceDestroy("w-old", "a", 5)).toEqual({ claimed: true });
		expect(releaseWorkspaceDestroy("w-old", "a")).toBe(true);
		expect(claimWorkspaceDestroy("w-old", "b")).toEqual({ claimed: true });
		await new Promise((resolve) => setTimeout(resolve, 15));
		expect(holdsWorkspaceDestroy("w-old", "b")).toBe(true);
		expect(await claimWorkspaceRestore("w-old")).toBeNull();
		expect(releaseWorkspaceDestroy("w-old", "b")).toBe(true);
	});

	it("closes the workspace's chats and says why that failed", async () => {
		const closed: string[] = [];
		const ok = setup(async (scopeId) => {
			closed.push(scopeId);
		});
		expect(
			(await ok({ action: "closeChats", workspaceId: "w1" })).body,
		).toEqual({ result: { data: { error: null } } });
		expect(closed).toEqual(["w1"]);

		const failing = setup(async () => {
			throw new Error("agent did not stop");
		});
		expect(
			(await failing({ action: "closeChats", workspaceId: "w1" })).body,
		).toEqual({ result: { data: { error: "agent did not stop" } } });
	});
});

describe("POST /front-door/provision-account", () => {
	function setup(
		provisionAccount: (agent: string, dir: string) => Promise<void>,
	) {
		const app = new Hono();
		registerFrontDoorBridge({
			app,
			db: createTestDb(),
			eventBus: recordingBus().bus,
			hostAuth: {
				validate: (request) =>
					request.headers.get("authorization") === "Bearer secret",
				validateToken: () => false,
			},
			provisionAccount,
		});
		return async (body: unknown, authorization = "Bearer secret") => {
			const response = await app.request("/front-door/provision-account", {
				method: "POST",
				headers: { authorization },
				body: JSON.stringify(body),
			});
			return { status: response.status, body: await response.json() };
		};
	}

	it("provisions the account it is given, with no discovery check", async () => {
		const seen: string[][] = [];
		const call = setup(async (agent, dir) => {
			seen.push([agent, dir]);
		});
		expect(
			(await call({ agent: "claude", dir: "/x" }, "Bearer no")).status,
		).toBe(401);
		expect((await call({ agent: "gemini", dir: "/x" })).status).toBe(400);
		expect((await call({ agent: "codex", dir: "" })).status).toBe(400);
		const claude = await call({ agent: "claude", dir: "/not/discovered" });
		expect(claude).toEqual({
			status: 200,
			body: { result: { data: { error: null } } },
		});
		await call({ agent: "codex", dir: "/codex-home" });
		expect(seen).toEqual([
			["claude", "/not/discovered"],
			["codex", "/codex-home"],
		]);
	});

	it("answers a failure as an error", async () => {
		const call = setup(async () => {
			throw new Error("no room");
		});
		expect(await call({ agent: "claude", dir: "/x" })).toEqual({
			status: 500,
			body: { error: { message: "no room" } },
		});
	});
});
