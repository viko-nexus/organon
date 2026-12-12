// Run from app/: bun test ./packages/host-service/test/integration/chat-read-parity.ts
import { expect, test } from "bun:test";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { createChatRouter, createChatRuntime } from "@organon/chat-runtime";
import { createBunChatDb } from "@organon/chat-runtime/testing";
import { createTRPCClient, httpBatchLink } from "@trpc/client";
import { fetchRequestHandler } from "@trpc/server/adapters/fetch";

test("the front door returns the original chat read results", async () => {
	const dataDir = mkdtempSync(join(tmpdir(), "organon-chat-read-parity-"));
	const runtime = createChatRuntime({ dataDir, openDatabase: createBunChatDb });
	const router = createChatRouter(runtime, { resolveCwd: () => dataDir });
	const endpoint = "/chat-v3/trpc";
	const secret = "fixture-only";
	const upstream = Bun.serve({
		hostname: "127.0.0.1",
		port: 0,
		fetch(request) {
			if (request.headers.get("authorization") !== `Bearer ${secret}`) {
				return new Response(null, { status: 401 });
			}
			if (new URL(request.url).pathname === "/front-door/chat-live") {
				return Response.json({ closed: "terminal" });
			}
			return fetchRequestHandler({ endpoint, req: request, router });
		},
	});
	const binary = resolve(
		import.meta.dir,
		"../../../../../app-rs/target/debug/organon-next-host",
	);
	const host = Bun.spawn([binary, "serve"], {
		env: {
			PATH: process.env.PATH,
			HOST_SERVICE_SECRET: secret,
			HOST_DB_PATH: join(dataDir, "host.db"),
			ORGANON_NEXT_UPSTREAM: upstream.url.origin,
		},
		stdout: "pipe",
		stderr: "inherit",
	});
	try {
		const reader = host.stdout.pipeThrough(new TextDecoderStream()).getReader();
		let stdout = "";
		let address: string | undefined;
		while (!address) {
			const { value, done } = await reader.read();
			if (done) throw new Error("Rust front door exited before binding");
			stdout += value;
			address = stdout.match(/listening on (127\.0\.0\.1:\d+)/)?.[1];
		}
		reader.releaseLock();

		const open = runtime.journal.open({
			sessionId: "closed",
			scopeId: "workspace",
			harness: "fake",
		});
		const add = runtime.journal.append.bind(runtime.journal, "closed");
		add({
			type: "session",
			session: { harness: "fake", status: "dead", title: "Café" },
		});
		add({
			type: "turn",
			turn: { id: "turn", status: "failed", startedAtMs: 1 },
		});
		add({
			type: "item",
			turnId: "turn",
			item: {
				id: "parent",
				kind: "tool_call",
				startedAtMs: 2,
				title: "t".repeat(201),
				status: "completed",
				toolName: "Task",
				content: [],
				rawOutput: "body",
				subagent: true,
			},
		});
		add({
			type: "item",
			turnId: "turn",
			item: {
				id: "child",
				kind: "agent_message",
				startedAtMs: 3,
				parentItemId: "parent",
				text: "nested",
			},
		});
		add({
			type: "item",
			turnId: "turn",
			item: {
				id: "error",
				kind: "notice",
				startedAtMs: 4,
				noticeKind: "error",
				text: "fixture error",
			},
		});
		runtime.sessions.markClosed("closed", { byUser: true });
		const getLive = runtime.live.get.bind(runtime.live);
		runtime.live.get = (id) =>
			id === "closed"
				? ({ terminalId: "terminal" } as NonNullable<
						ReturnType<typeof getLive>
					>)
				: getLive(id);

		const client = (base: string) =>
			createTRPCClient<typeof router>({
				links: [
					httpBatchLink({
						url: `${base}${endpoint}`,
						headers: { Authorization: `Bearer ${secret}` },
					}),
				],
			});
		const input = { sessionId: "closed" };
		const read = (client: ReturnType<typeof client>) =>
			Promise.all([
				client.listSessions.query({ workspaceId: "workspace", query: "CAFÉ" }),
				client.getSession.query(input),
				client.getItems.query({ ...input, limit: 2 }),
				client.getItems.query({
					...input,
					before: { epoch: open.epoch, seq: 5 },
					nestedSubagents: true,
				}),
				client.getOutline.query(input),
				client.getItemBodies.query({
					...input,
					itemIds: ["child", "parent", "parent"],
				}),
			]);
		const front = `http://${address}`;
		expect(await read(client(front))).toEqual(
			await read(client(upstream.url.origin)),
		);
		const stats = await fetch(`${front}/next/stats`, {
			headers: { Authorization: `Bearer ${secret}` },
		});
		expect((await stats.json()).rustCalls).toBe(6);
	} finally {
		host.kill();
		await host.exited;
		upstream.stop(true);
		await runtime.dispose();
		rmSync(dataDir, { recursive: true, force: true });
	}
});
