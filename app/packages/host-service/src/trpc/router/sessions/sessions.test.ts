import { Database } from "bun:sqlite";
import { beforeEach, describe, expect, test } from "bun:test";
import { resolve } from "node:path";
import { drizzle } from "drizzle-orm/bun-sqlite";
import { migrate } from "drizzle-orm/bun-sqlite/migrator";
import type { RustHostChats } from "../../../chat-agents/rustHostChats";
import type { HostDb } from "../../../db";
import * as schema from "../../../db/schema";
import { TerminalAgentStore } from "../../../terminal-agents";
import type { HostServiceContext } from "../../../types";
import { sessionsRouter } from "./sessions";

const WORKSPACE = "11111111-1111-4111-8111-111111111111";
const GONE_WORKSPACE = "22222222-2222-4222-8222-222222222222";
const RUST = "rust:33333333-3333-4333-8333-333333333333";
let ctx: HostServiceContext;
let caller: ReturnType<typeof sessionsRouter.createCaller>;
let creates: object[];
let prompts: object[];
let sends: object[];
let closes: object[];

function rustHost(): RustHostChats {
	return {
		create: async (start) => {
			creates.push(start);
			const terminalId = start.terminalId ?? null;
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
		close: async (input) => {
			closes.push(input);
		},
		cutOff: async () => [],
		resumeCutOff: async () => 0,
		keepCutOffPaused: async () => undefined,
	};
}

beforeEach(() => {
	creates = [];
	prompts = [];
	sends = [];
	closes = [];
	const db = drizzle(new Database(":memory:"), {
		schema,
	}) as unknown as HostDb;
	migrate(db as never, {
		migrationsFolder: resolve(import.meta.dir, "../../../../drizzle"),
	});
	db.insert(schema.projects).values({ id: "project", repoPath: "/repo" }).run();
	db.insert(schema.workspaces)
		.values({
			id: WORKSPACE,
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
	ctx = {
		db,
		runtime: { rustChats: rustHost() },
		terminalAgentStore: new TerminalAgentStore(),
		isAuthenticated: true,
	} as unknown as HostServiceContext;
	caller = sessionsRouter.createCaller(ctx);
});

test("the launch prompt covers the chats the Rust host cut off", async () => {
	const there = { sessionId: RUST, workspaceId: WORKSPACE, title: null };
	let reachable = true;
	let paused = false;
	ctx.runtime.rustChats = {
		...rustHost(),
		cutOff: async () => {
			if (!reachable) throw new Error("connection refused");
			return [there];
		},
		resumeCutOff: async () => 2,
		keepCutOffPaused: async () => {
			paused = true;
		},
	};
	expect(await caller.closedMidTurn()).toEqual([there]);
	expect(await caller.resumeClosedMidTurn()).toEqual({ resumed: 2 });
	await caller.keepClosedMidTurnPaused();
	expect(paused).toBe(true);
	reachable = false;
	expect(await caller.closedMidTurn()).toEqual([]);
});

test("an agent can chat only behind the Rust host", async () => {
	expect(await caller.capabilities({ agent: "claude" })).toEqual({
		supported: true,
	});
	expect(await caller.capabilities({ agent: "unsupported" })).toEqual({
		supported: false,
	});
	await expect(
		caller.create({ workspaceId: WORKSPACE, agent: "unsupported" }),
	).rejects.toMatchObject({ code: "BAD_REQUEST" });

	ctx.runtime.rustChats = undefined;
	expect(await caller.capabilities({ agent: "claude" })).toEqual({
		supported: false,
	});
	await expect(
		caller.create({ workspaceId: WORKSPACE, agent: "claude" }),
	).rejects.toMatchObject({ code: "PRECONDITION_FAILED" });
	expect(creates).toHaveLength(0);
});

describe("chats the Rust host runs", () => {
	test("a create goes there and its prompt follows", async () => {
		const created = await caller.create({
			workspaceId: WORKSPACE,
			agent: "claude",
			prompt: "go",
		});
		expect(created).toMatchObject({ sessionId: RUST, label: "Claude" });
		expect(creates).toMatchObject([
			{ harness: "claude-acp", agentConfigId: "claude-config" },
		]);
		expect(prompts).toMatchObject([
			{ sessionId: RUST, content: [{ type: "text", text: "go" }] },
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
		expect(creates).toHaveLength(1);
		expect(sends).toMatchObject([{ sessionId: RUST, prompt: "more" }]);

		ctx.terminalAgentStore.endChat(first.terminalId);
		await caller.create(again);
		expect(creates).toHaveLength(2);
	});

	test("a close goes there for any chat", async () => {
		await caller.close({ workspaceId: WORKSPACE, sessionId: RUST });
		await caller.close({ workspaceId: WORKSPACE, sessionId: "node-chat" });
		expect(closes).toEqual([
			{ sessionId: RUST, userClosed: true },
			{ sessionId: "node-chat", userClosed: true },
		]);
		await expect(
			caller.close({ workspaceId: GONE_WORKSPACE, sessionId: RUST }),
		).rejects.toMatchObject({ code: "NOT_FOUND" });
		ctx.runtime.rustChats = undefined;
		await expect(
			caller.close({ workspaceId: WORKSPACE, sessionId: RUST }),
		).rejects.toMatchObject({ code: "PRECONDITION_FAILED" });
	});
});

test("what the Rust host hands on names a chat no agent runs", async () => {
	const input = { workspaceId: WORKSPACE, sessionId: "node-chat" };
	for (const call of [
		() => caller.list({ workspaceId: WORKSPACE }),
		() => caller.get(input),
		() => caller.read(input),
		() => caller.resume(input),
	])
		await expect(call()).rejects.toMatchObject({
			code: "PRECONDITION_FAILED",
		});
	await expect(
		caller.send({ ...input, prompt: "hello" }),
	).rejects.toMatchObject({ code: "CONFLICT" });
	await expect(
		caller.get({ workspaceId: GONE_WORKSPACE, sessionId: "node-chat" }),
	).rejects.toMatchObject({ code: "NOT_FOUND" });
	expect(sends).toHaveLength(0);
});
