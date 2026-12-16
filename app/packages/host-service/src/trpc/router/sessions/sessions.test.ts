import { Database } from "bun:sqlite";
import { afterEach, beforeEach, describe, expect, test } from "bun:test";
import { resolve } from "node:path";
import {
	type ChatRuntime,
	chatSessionsLocal,
	FakeHarness,
	type HarnessFactoryOptions,
	type HarnessStartOptions,
} from "@organon/chat-runtime";
import { createTestRuntime, waitFor } from "@organon/chat-runtime/testing";
import { eq } from "drizzle-orm";
import { drizzle } from "drizzle-orm/bun-sqlite";
import { migrate } from "drizzle-orm/bun-sqlite/migrator";
import type { HostDb } from "../../../db";
import * as schema from "../../../db/schema";
import { TerminalAgentStore } from "../../../terminal-agents";
import type { HostServiceContext } from "../../../types";
import { createChatSessionInWorkspace } from "./session-service";
import { sessionsRouter } from "./sessions";

const WORKSPACE = "11111111-1111-4111-8111-111111111111";
const OTHER_WORKSPACE = "22222222-2222-4222-8222-222222222222";
let runtime: ChatRuntime;
let db: HostDb;
let startDead: boolean;
let launches: HarnessFactoryOptions[];
let starts: HarnessStartOptions[];
let caller: ReturnType<typeof sessionsRouter.createCaller>;
let ctx: HostServiceContext;

beforeEach(() => {
	startDead = false;
	launches = [];
	starts = [];
	const sqlite = new Database(":memory:");
	db = drizzle(sqlite, { schema }) as unknown as HostDb;
	migrate(db as never, {
		migrationsFolder: resolve(import.meta.dir, "../../../../drizzle"),
	});
	db.insert(schema.projects).values({ id: "project", repoPath: "/repo" }).run();
	for (const id of [WORKSPACE, OTHER_WORKSPACE])
		db.insert(schema.workspaces)
			.values({
				id,
				projectId: "project",
				worktreePath: "/repo",
				branch: "main",
				name: "fixture",
			})
			.run();
	db.insert(schema.hostAgentConfigs)
		.values({
			id: "claude-config",
			presetId: "claude",
			command: "claude",
			promptTransport: "argv",
			label: "Claude",
			displayOrder: 0,
		})
		.run();
	const terminalAgentStore = new TerminalAgentStore();
	runtime = createTestRuntime({
		observer: {
			started: (options) => {
				if (options.terminalId)
					terminalAgentStore.recordChatEvent({
						terminalId: options.terminalId,
						workspaceId: options.scopeId,
						agentId: "claude",
						chatSessionId: options.sessionId,
						eventType: "Stop",
						occurredAt: Date.now(),
					});
			},
			published() {},
			stopped() {},
		},
		harnesses: new Map([
			[
				"claude-acp",
				(options: HarnessFactoryOptions) => {
					launches.push(options);
					const harness = new FakeHarness({
						start: [
							{
								kind: "session",
								session: {
									status: startDead ? "dead" : "idle",
									harnessSessionId:
										options.resume?.harnessSessionId ??
										`native-${options.sessionId}`,
								},
							},
						],
						turns: [[], []],
					});
					const start = harness.start.bind(harness);
					harness.start = (startOptions) => {
						starts.push(startOptions);
						return start(startOptions);
					};
					return harness;
				},
			],
		]),
	});
	ctx = {
		db,
		runtime: { chat: () => runtime },
		terminalAgentStore,
		isAuthenticated: true,
	} as unknown as HostServiceContext;
	caller = sessionsRouter.createCaller(ctx);
});
afterEach(async () => {
	await runtime.dispose();
});

test("the launch prompt covers the chats both hosts cut off", async () => {
	const here = { sessionId: "node-1", workspaceId: WORKSPACE, title: "Node" };
	const there = { sessionId: "rust-1", workspaceId: WORKSPACE, title: null };
	let reachable = true;
	const answered: string[] = [];
	ctx.runtime.closedMidTurn = {
		list: () => [here],
		resume: async () => 1,
		keepPaused: () => answered.push("node"),
	};
	ctx.runtime.rustChats = {
		create: async () => null,
		prompt: async () => undefined,
		send: async ({ sessionId }) => ({ sessionId }),
		close: async () => undefined,
		cutOff: async () => {
			if (!reachable) throw new Error("connection refused");
			return [there];
		},
		resumeCutOff: async () => 2,
		keepCutOffPaused: async () => {
			answered.push("rust");
		},
	};
	expect(await caller.closedMidTurn()).toEqual([here, there]);
	expect(await caller.resumeClosedMidTurn()).toEqual({ resumed: 3 });
	await caller.keepClosedMidTurnPaused();
	expect(answered).toEqual(["node", "rust"]);
	reachable = false;
	expect(await caller.closedMidTurn()).toEqual([here]);
});

describe("chats the Rust host runs", () => {
	const RUST = "rust:33333333-3333-4333-8333-333333333333";
	let creates: object[];
	let prompts: object[];
	let sends: object[];
	const input = { workspaceId: WORKSPACE, sessionId: RUST };

	beforeEach(() => {
		creates = [];
		prompts = [];
		sends = [];
		ctx.runtime.rustChats = {
			create: async (start) => {
				creates.push(start);
				const terminalId = start.terminalId ?? null;
				runtime.db
					.insert(chatSessionsLocal)
					.values({
						sessionId: RUST,
						scopeId: start.workspaceId,
						harness: start.harness,
						harnessSessionId: "native",
						epoch: "e",
						status: "idle",
						updatedAt: 1,
					})
					.onConflictDoNothing()
					.run();
				ctx.terminalAgentStore.recordChatEvent({
					terminalId: terminalId ?? RUST,
					workspaceId: start.workspaceId,
					agentId: "claude",
					chatSessionId: RUST,
					eventType: "Stop",
					occurredAt: 1,
				});
				return { sessionId: RUST, terminalId };
			},
			prompt: async (prompt) => {
				prompts.push(prompt);
			},
			send: async (message) => {
				sends.push(message);
				return { sessionId: message.sessionId };
			},
			close: async () => undefined,
			cutOff: async () => [],
			resumeCutOff: async () => 0,
			keepCutOffPaused: async () => undefined,
		};
	});

	test("a create goes there and its prompt follows", async () => {
		const created = await caller.create({
			workspaceId: WORKSPACE,
			agent: "claude",
			prompt: "go",
		});
		expect(created.sessionId).toBe(RUST);
		expect(creates).toMatchObject([
			{ harness: "claude-acp", agentConfigId: "claude-config" },
		]);
		expect(prompts).toMatchObject([
			{ sessionId: RUST, content: [{ type: "text", text: "go" }] },
		]);
		expect(launches).toHaveLength(0);
		expect(await caller.get(input)).toMatchObject({ live: true });
		expect(await caller.list({ workspaceId: WORKSPACE })).toMatchObject([
			{ sessionId: RUST, live: true },
		]);
	});

	test("a later prompt goes on in the chat while it runs", async () => {
		const first = await caller.create({
			workspaceId: WORKSPACE,
			agent: "claude",
		});
		const again = {
			workspaceId: WORKSPACE,
			agent: "claude",
			continueSessionId: RUST,
			prompt: "more",
		};
		expect(await caller.create(again)).toEqual(first);
		expect(await caller.resume(input)).toMatchObject({
			sessionId: RUST,
			terminalId: first.terminalId,
		});
		expect(creates).toHaveLength(1);
		expect(sends).toMatchObject([{ sessionId: RUST, prompt: "more" }]);

		ctx.terminalAgentStore.endChat(first.terminalId);
		const second = await caller.create(again);
		ctx.terminalAgentStore.endChat(second.terminalId);
		await caller.resume(input);
		expect(creates).toHaveLength(3);
		expect(creates[2]).toMatchObject({
			resume: { harnessSessionId: "native" },
		});
	});
});

describe("sessions router", () => {
	test("continues the same conversation for a second config of the provider", async () => {
		db.insert(schema.hostAgentConfigs)
			.values({
				id: "second-claude-config",
				presetId: "claude",
				command: "claude",
				promptTransport: "argv",
				label: "Claude work",
				displayOrder: 1,
			})
			.run();
		const created = await caller.create({
			workspaceId: WORKSPACE,
			agent: "second-claude-config",
		});
		await waitFor(
			() => runtime.live.get(created.sessionId)?.state.status === "idle",
		);
		const continued = await caller.create({
			workspaceId: WORKSPACE,
			agent: "second-claude-config",
			continueSessionId: created.sessionId,
			prompt: "Continue the same work",
		});
		expect(continued.sessionId).toBe(created.sessionId);
		expect(launches).toHaveLength(1);
	});

	test("does not continue or return a dead adapter as a live chat", async () => {
		startDead = true;
		const created = await caller.create({
			workspaceId: WORKSPACE,
			agent: "claude",
		});
		await waitFor(
			() => runtime.live.get(created.sessionId)?.state.status === "dead",
		);
		await expect(
			caller.send({
				workspaceId: WORKSPACE,
				sessionId: created.sessionId,
				prompt: "hello",
			}),
		).rejects.toMatchObject({ code: "CONFLICT" });
		startDead = false;
		const resumed = await caller.resume({
			workspaceId: WORKSPACE,
			sessionId: created.sessionId,
		});
		expect(resumed.sessionId).not.toBe(created.sessionId);
		const continued = await caller.create({
			workspaceId: WORKSPACE,
			agent: "claude",
			continueSessionId: created.sessionId,
			prompt: "continue",
		});
		expect(continued.sessionId).not.toBe(created.sessionId);
	});
	test("rejects unsupported agents without terminal fallback", async () => {
		expect(await caller.capabilities({ agent: "unsupported" })).toEqual({
			supported: false,
		});
		await expect(
			caller.create({ workspaceId: WORKSPACE, agent: "unsupported" }),
		).rejects.toMatchObject({ code: "BAD_REQUEST" });
		expect(launches).toHaveLength(0);
	});

	test("creates an ACP session with a real session id and deduplicates the initial prompt", async () => {
		const input = {
			workspaceId: WORKSPACE,
			agent: "claude",
			commandId: crypto.randomUUID(),
			prompt: "Review this change",
		};
		const created = await caller.create(input);
		await waitFor(
			() => runtime.sessions.get(created.sessionId)?.harnessSessionId != null,
		);
		const repeated = await caller.create(input);
		expect(repeated).toEqual(created);
		expect(created.kind).toBe("chat");
		expect(created.terminalId).not.toBe(created.sessionId);
		expect(launches).toHaveLength(1);
		expect(launches[0]?.harness).toBe("claude-acp");
		const page = await caller.read({
			workspaceId: WORKSPACE,
			sessionId: created.sessionId,
		});
		expect(
			page.ok &&
				page.envelopes.filter(
					(entry) =>
						entry.event.type === "item" &&
						entry.event.item.kind === "user_message",
				),
		).toHaveLength(1);
	});

	test("starts the agent at the reasoning effort the caller asked for", async () => {
		const created = await createChatSessionInWorkspace(ctx, {
			workspaceId: WORKSPACE,
			agent: "claude",
			prompt: "go",
			effort: "high",
		});
		expect(created.kind).toBe("chat");
		await waitFor(() => starts.length > 0);
		expect(starts[0]?.effortId).toBe("high");
	});

	test("launches under the terminal id a cloud launch was promised", async () => {
		const terminalId = crypto.randomUUID();
		const created = await createChatSessionInWorkspace(
			ctx,
			{ workspaceId: WORKSPACE, agent: "claude", prompt: "go" },
			{ terminalId },
		);
		expect(created.terminalId).toBe(terminalId);
		expect(runtime.live.get(created.sessionId)?.terminalId).toBe(terminalId);
	});

	test("pages read with the before cursor without duplicate or lost events", async () => {
		const created = await caller.create({
			workspaceId: WORKSPACE,
			agent: "claude",
		});
		const input = { workspaceId: WORKSPACE, sessionId: created.sessionId };
		await waitFor(
			() => runtime.live.get(created.sessionId)?.state.status === "idle",
		);
		for (const prompt of ["First", "Second", "Third", "Fourth"]) {
			await caller.send({ ...input, prompt });
		}
		const newest = await caller.read({ ...input, limit: 2 });
		if (!newest.ok || !newest.nextBefore) throw new Error("expected a page");
		const older = await caller.read({
			...input,
			limit: 2,
			before: newest.nextBefore,
		});
		if (!older.ok) throw new Error(older.reset);
		const full = await caller.read(input);
		if (!full.ok) throw new Error(full.reset);
		const seqs = (page: { envelopes: { cursor: { seq: number } }[] }) =>
			page.envelopes.map((entry) => entry.cursor.seq);
		const newestSeq = seqs(newest).at(-1) ?? -1;

		expect(older.nextBefore).toEqual(older.envelopes[0]?.cursor ?? null);
		expect([...seqs(older), ...seqs(newest)]).toEqual(
			seqs(full)
				.filter((seq) => seq <= newestSeq)
				.slice(-4),
		);

		await expect(
			caller.read({
				...input,
				workspaceId: OTHER_WORKSPACE,
				before: newest.nextBefore,
			}),
		).rejects.toMatchObject({ code: "NOT_FOUND" });
		await expect(
			caller.read({ ...input, before: { epoch: "", seq: -1 } }),
		).rejects.toMatchObject({ code: "BAD_REQUEST" });
	});

	test("scopes read, send and close to the requested workspace", async () => {
		const created = await caller.create({
			workspaceId: WORKSPACE,
			agent: "claude",
		});
		expect(await caller.list({ workspaceId: OTHER_WORKSPACE })).toEqual([]);
		const input = {
			workspaceId: OTHER_WORKSPACE,
			sessionId: created.sessionId,
		};
		await expect(caller.get(input)).rejects.toMatchObject({
			code: "NOT_FOUND",
		});
		await expect(
			caller.send({ ...input, prompt: "wrong workspace" }),
		).rejects.toMatchObject({ code: "NOT_FOUND" });
		await expect(caller.close(input)).rejects.toMatchObject({
			code: "NOT_FOUND",
		});
		expect(runtime.live.get(created.sessionId)).not.toBeNull();
	});

	test("continues a live chat by session id and resumes a stopped provider conversation", async () => {
		const created = await caller.create({
			workspaceId: WORKSPACE,
			agent: "claude",
		});
		await waitFor(
			() => runtime.sessions.get(created.sessionId)?.status === "idle",
		);
		const continued = await caller.create({
			workspaceId: WORKSPACE,
			agent: "claude",
			continueSessionId: created.sessionId,
			prompt: "Continue",
		});
		expect(continued.sessionId).toBe(created.sessionId);
		expect(launches).toHaveLength(1);
		await caller.close({
			workspaceId: WORKSPACE,
			sessionId: created.sessionId,
		});
		await expect(
			caller.send({
				workspaceId: WORKSPACE,
				sessionId: created.sessionId,
				prompt: "stopped",
			}),
		).rejects.toMatchObject({ code: "CONFLICT" });
		const resumed = await caller.resume({
			workspaceId: WORKSPACE,
			sessionId: created.sessionId,
		});
		expect(resumed.sessionId).not.toBe(created.sessionId);
		expect(launches[1]?.resume?.harnessSessionId).toBe(
			`native-${created.sessionId}`,
		);
	});
	test("resumes on the stored config, else on the default account with a notice", async () => {
		db.insert(schema.hostAgentConfigs)
			.values({
				id: "personal-config",
				presetId: "custom",
				command: "claude",
				promptTransport: "argv",
				label: "Claude (personal)",
				displayOrder: 1,
			})
			.run();
		const stopAndResume = async (sessionId: string) => {
			await waitFor(() => runtime.sessions.get(sessionId)?.status === "idle");
			await caller.close({ workspaceId: WORKSPACE, sessionId });
			return caller.resume({ workspaceId: WORKSPACE, sessionId });
		};
		const created = await caller.create({
			workspaceId: WORKSPACE,
			agent: "personal-config",
		});
		const second = await caller.create({
			workspaceId: WORKSPACE,
			agent: "personal-config",
		});
		const kept = await stopAndResume(created.sessionId);
		expect(launches.at(-1)?.agentConfigId).toBe("personal-config");
		expect("notice" in kept).toBe(false);

		db.update(schema.hostAgentConfigs)
			.set({ command: "codex" })
			.where(eq(schema.hostAgentConfigs.id, "personal-config"))
			.run();
		const moved = await stopAndResume(kept.sessionId);
		expect("notice" in moved && moved.notice).toContain("no longer runs");
		expect(launches.at(-1)?.agentConfigId).toBeUndefined();
		expect(runtime.sessions.get(moved.sessionId)?.agentConfigId).toBeNull();
		expect(launches.at(-1)?.resume?.harnessSessionId).toBe(
			`native-${created.sessionId}`,
		);

		const again = await stopAndResume(moved.sessionId);
		expect("notice" in again).toBe(false);

		db.delete(schema.hostAgentConfigs)
			.where(eq(schema.hostAgentConfigs.id, "personal-config"))
			.run();
		const deleted = await stopAndResume(second.sessionId);
		expect("notice" in deleted && deleted.notice).toContain("was deleted");
		expect(launches.at(-1)?.agentConfigId).toBeUndefined();
	});
});
