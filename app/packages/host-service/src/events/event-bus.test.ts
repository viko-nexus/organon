import { describe, expect, it } from "bun:test";
import type { DetectedPort } from "@organon/port-scanner";
import type { HostDb } from "../db";
import { portManager } from "../ports/port-manager";
import type { WorkspaceFilesystemManager } from "../runtime/filesystem";
import { EventBus } from "./event-bus";
import type { GitWatcher } from "./git-watcher";
import { createRustEvents } from "./rust-events";
import type { ServerMessage } from "./types";

function createEventBus(): EventBus {
	return new EventBus({
		db: {} as unknown as HostDb,
		filesystem: {
			resolveWorkspaceRoot: () => "/tmp/missing-workspace",
		} as unknown as WorkspaceFilesystemManager,
		gitWatcher: {
			onChanged: () => () => {},
		} as unknown as GitWatcher,
	});
}

describe("EventBus agent binding events", () => {
	it("broadcasts invalidation-only binding changes to every client", () => {
		const eventBus = createEventBus();
		const sentMessages: string[] = [];
		const socket = {
			readyState: 1,
			send(data: string) {
				sentMessages.push(data);
			},
			close() {},
		};
		eventBus.handleOpen(socket);

		eventBus.broadcastAgentBindingsChanged({
			workspaceId: "workspace-1",
			occurredAt: 1_700_000_000_000,
		});

		expect(sentMessages).toHaveLength(1);
		expect(JSON.parse(sentMessages[0] ?? "{}")).toEqual({
			type: "agent:bindings-changed",
			workspaceId: "workspace-1",
			occurredAt: 1_700_000_000_000,
		});
	});
});

describe("EventBus chat session events", () => {
	it("nudges every client to refetch a workspace's chat sessions", () => {
		const eventBus = createEventBus();
		const sentMessages: string[] = [];
		eventBus.handleOpen({
			readyState: 1,
			send(data: string) {
				sentMessages.push(data);
			},
			close() {},
		});

		eventBus.broadcastChatSessionsChanged({
			workspaceId: "workspace-1",
			occurredAt: 1_700_000_000_000,
		});

		expect(sentMessages.map((data) => JSON.parse(data))).toEqual([
			{
				type: "chat:sessions-changed",
				workspaceId: "workspace-1",
				occurredAt: 1_700_000_000_000,
			},
		]);
	});
});

describe("EventBus port events", () => {
	it("broadcasts port changes from the shared port manager and removes listeners on close", () => {
		const eventBus = createEventBus();
		const sentMessages: string[] = [];
		const socket = {
			readyState: 1,
			send(data: string) {
				sentMessages.push(data);
			},
			close() {},
		};
		const port: DetectedPort = {
			port: 5173,
			pid: 123,
			processName: "vite",
			terminalId: "terminal-1",
			workspaceId: "workspace-1",
			detectedAt: 1_700_000_000_000,
			address: "127.0.0.1",
		};

		eventBus.handleOpen(socket);
		eventBus.start();
		eventBus.start();
		portManager.emit("port:add", port);

		expect(sentMessages).toHaveLength(1);
		const message = JSON.parse(sentMessages[0] ?? "{}");
		expect(message).toMatchObject({
			type: "port:changed",
			workspaceId: "workspace-1",
			eventType: "add",
			port,
			label: null,
		});
		expect(typeof message.occurredAt).toBe("number");

		portManager.emit("port:remove", port);
		expect(sentMessages).toHaveLength(2);
		expect(JSON.parse(sentMessages[1] ?? "{}")).toMatchObject({
			type: "port:changed",
			workspaceId: "workspace-1",
			eventType: "remove",
			port,
			label: null,
		});

		eventBus.close();
		portManager.emit("port:add", port);
		expect(sentMessages).toHaveLength(2);
	});
});

describe("EventBus fs:watch-file", () => {
	async function createFileWatchHarness(pruned: boolean) {
		const fs = await import("node:fs/promises");
		const os = await import("node:os");
		const path = await import("node:path");
		const root = await fs.realpath(
			await fs.mkdtemp(path.join(os.tmpdir(), "eb-watchfile-")),
		);
		const eventBus = new EventBus({
			db: {} as unknown as HostDb,
			filesystem: {
				resolveWorkspaceRoot: () => root,
				isPathPrunedFromWatch: () => pruned,
			} as unknown as WorkspaceFilesystemManager,
			gitWatcher: { onChanged: () => () => {} } as unknown as GitWatcher,
		});
		const sent: Array<{ type: string; events?: unknown[] }> = [];
		const socket = {
			readyState: 1,
			send(data: string) {
				sent.push(JSON.parse(data));
			},
			close() {},
		};
		eventBus.handleOpen(socket);
		return { root, eventBus, socket, sent, fs, path };
	}

	it("dedupes duplicate watch commands (one unwatch stops delivery)", async () => {
		const { root, eventBus, socket, sent, fs, path } =
			await createFileWatchHarness(true);
		const file = path.join(root, "buildout-file.js");
		await fs.writeFile(file, "v0");
		const watch = JSON.stringify({
			type: "fs:watch-file",
			workspaceId: "ws-1",
			absolutePath: file,
		});
		eventBus.handleMessage(socket, watch);
		// Duplicate watch must not install a second watcher.
		eventBus.handleMessage(socket, watch);
		await new Promise((r) => setTimeout(r, 250));

		// A single unwatch disposes the only watcher there should be. If the
		// duplicate had installed a second one, it would survive this and keep
		// delivering. Asserting silence is deterministic; asserting an exact
		// event count is not, because OS file watchers coalesce or double-fire
		// a single write differently per platform.
		eventBus.handleMessage(
			socket,
			JSON.stringify({
				type: "fs:unwatch-file",
				workspaceId: "ws-1",
				absolutePath: file,
			}),
		);
		sent.length = 0;

		await fs.writeFile(file, "v1");
		await new Promise((r) => setTimeout(r, 600));

		expect(sent.filter((m) => m.type === "fs:events")).toHaveLength(0);

		eventBus.handleClose(socket);
		await fs.rm(root, { recursive: true, force: true });
	}, 15_000);

	it("is a no-op for a covered path (the recursive watcher owns delivery)", async () => {
		const { root, eventBus, socket, sent, fs, path } =
			await createFileWatchHarness(false);
		const file = path.join(root, "src-file.ts");
		await fs.writeFile(file, "v0");
		eventBus.handleMessage(
			socket,
			JSON.stringify({
				type: "fs:watch-file",
				workspaceId: "ws-1",
				absolutePath: file,
			}),
		);
		await new Promise((r) => setTimeout(r, 250));

		await fs.writeFile(file, "v1");
		await new Promise((r) => setTimeout(r, 500));

		expect(sent.filter((m) => m.type === "fs:events")).toHaveLength(0);

		// Unwatch of the no-op entry must not throw or leak.
		eventBus.handleMessage(
			socket,
			JSON.stringify({
				type: "fs:unwatch-file",
				workspaceId: "ws-1",
				absolutePath: file,
			}),
		);
		eventBus.handleClose(socket);
		await fs.rm(root, { recursive: true, force: true });
	}, 15_000);

	it("rejects paths outside the workspace root", async () => {
		const { root, eventBus, socket, sent, fs } =
			await createFileWatchHarness(true);
		for (const bad of ["/etc/hosts", `${root}/../escape.txt`, "relative.txt"]) {
			eventBus.handleMessage(
				socket,
				JSON.stringify({
					type: "fs:watch-file",
					workspaceId: "ws-1",
					absolutePath: bad,
				}),
			);
		}
		const errors = sent.filter((m) => m.type === "error");
		expect(errors).toHaveLength(3);
		eventBus.handleClose(socket);
		await fs.rm(root, { recursive: true, force: true });
	});
});

describe("EventBus fs:watch", () => {
	it("lets a client re-watch after the stream failed", async () => {
		let attaches = 0;
		let returned = 0;
		const eventBus = new EventBus({
			db: {} as unknown as HostDb,
			filesystem: {
				resolveWorkspaceRoot: () => "/repo/worktree",
				getServiceForWorkspace: () => ({
					watchPath: () => ({
						[Symbol.asyncIterator]: () => ({
							next: async () => {
								attaches += 1;
								throw new Error("inotify_add_watch failed");
							},
							return: async () => {
								returned += 1;
								return { done: true, value: undefined };
							},
						}),
					}),
				}),
			} as unknown as WorkspaceFilesystemManager,
			gitWatcher: { onChanged: () => () => {} } as unknown as GitWatcher,
		});
		const sent: Array<{ type: string }> = [];
		const socket = {
			readyState: 1,
			send(data: string) {
				sent.push(JSON.parse(data));
			},
			close() {},
		};
		const consoleError = console.error;
		console.error = () => {};
		try {
			eventBus.handleOpen(socket);
			const watch = JSON.stringify({ type: "fs:watch", workspaceId: "ws-1" });
			eventBus.handleMessage(socket, watch);
			await new Promise((resolve) => setTimeout(resolve, 10));
			expect(attaches).toBe(1);
			expect(returned).toBe(1);
			expect(sent.filter((m) => m.type === "error")).toHaveLength(1);

			eventBus.handleMessage(socket, watch);
			await new Promise((resolve) => setTimeout(resolve, 10));
			expect(attaches).toBe(2);
		} finally {
			console.error = consoleError;
			eventBus.handleClose(socket);
		}
	});
});

describe("EventBus relay to the Rust host", () => {
	it("hands broadcasts to the relay, still runs listeners and sends per-client errors", () => {
		const relayed: ServerMessage[] = [];
		const eventBus = new EventBus({
			db: {} as unknown as HostDb,
			filesystem: {
				resolveWorkspaceRoot: () => {
					throw new Error("missing");
				},
			} as unknown as WorkspaceFilesystemManager,
			gitWatcher: { onChanged: () => () => {} } as unknown as GitWatcher,
			relay: (message) => relayed.push(message),
		});
		const sent: string[] = [];
		const socket = {
			readyState: 1,
			send: (data: string) => sent.push(data),
			close() {},
		};
		eventBus.handleOpen(socket);
		const heard: string[] = [];
		eventBus.onWorkspaceChanged((m) => heard.push(m.workspaceId));
		eventBus.onTerminalLifecycle((m) => heard.push(m.terminalId));

		eventBus.broadcastWorkspaceChanged({
			workspaceId: "w1",
			eventType: "deleted",
		} as never);
		eventBus.broadcastTerminalLifecycle({
			terminalId: "t1",
		} as never);
		eventBus.broadcastGitChanged("w2");
		eventBus.handleMessage(
			socket,
			JSON.stringify({ type: "fs:watch", workspaceId: "w3" }),
		);

		expect(heard).toEqual(["w1", "t1"]);
		expect(relayed.map((m) => m.type)).toEqual([
			"workspace:changed",
			"terminal:lifecycle",
			"git:changed",
		]);
		expect(sent.map((data) => JSON.parse(data))).toEqual([
			{ type: "error", message: "Workspace not found: w3" },
		]);
	});
});

describe("createRustEvents", () => {
	const event = (workspaceId: string): ServerMessage => ({
		type: "git:changed",
		workspaceId,
	});

	it("posts in order, one request in flight, with the queued events batched", async () => {
		const bodies: Array<{ epoch: string; seq: number; events: unknown[] }> = [];
		const answers: Array<(response: Response) => void> = [];
		const fetchImpl = ((url: string, init: RequestInit) => {
			expect(url).toBe("http://rust/next/events");
			expect((init.headers as Record<string, string>).authorization).toBe(
				"Bearer s",
			);
			bodies.push(JSON.parse(String(init.body)));
			return new Promise<Response>((resolve) => answers.push(resolve));
		}) as unknown as typeof fetch;
		const relay = createRustEvents(
			{ endpoint: "http://rust", secret: "s" },
			fetchImpl,
		);

		relay(event("a"));
		relay(event("b"));
		relay(event("c"));
		await Bun.sleep(0);
		expect(bodies).toHaveLength(1);
		answers.shift()?.(new Response("{}"));
		await Bun.sleep(0);
		expect(bodies.map((body) => [body.seq, body.events])).toEqual([
			[1, [event("a")]],
			[2, [event("b"), event("c")]],
		]);
		expect(bodies[1]?.epoch).toBe(bodies[0]?.epoch ?? "");
		answers.shift()?.(new Response("{}"));
		await Bun.sleep(0);
		expect(bodies).toHaveLength(2);
	});

	it("retries a failed batch once, then logs it and goes on", async () => {
		const sent: string[] = [];
		const fetchImpl = (async (_url: string, init: RequestInit) => {
			const body = JSON.parse(String(init.body));
			const id = body.events[0].workspaceId;
			sent.push(`${id}${body.seq}`);
			return new Response("{}", { status: id === "a" ? 500 : 200 });
		}) as unknown as typeof fetch;
		const errors: unknown[] = [];
		const original = console.error;
		console.error = (...args: unknown[]) => errors.push(args);
		try {
			const relay = createRustEvents(
				{ endpoint: "http://rust", secret: "s" },
				fetchImpl,
			);
			relay(event("a"));
			await Bun.sleep(0);
			relay(event("b"));
			await Bun.sleep(5);
		} finally {
			console.error = original;
		}
		// The retry repeats the batch's seq, so the Rust host can drop a duplicate.
		expect(sent).toEqual(["a1", "a1", "b2"]);
		expect(errors).toHaveLength(1);
	});

	it("keeps a batch under 1 MB and sends a larger event alone", async () => {
		const sizes: number[][] = [];
		const fetchImpl = (async (_url: string, init: RequestInit) => {
			const body = JSON.parse(String(init.body));
			sizes.push(
				body.events.map((e: { pad?: string }) => (e.pad ?? "").length),
			);
			return new Response("{}");
		}) as unknown as typeof fetch;
		const relay = createRustEvents(
			{ endpoint: "http://rust", secret: "s" },
			fetchImpl,
		);
		const big = (kb: number) =>
			({
				...event("w"),
				pad: "x".repeat(kb * 1024),
			}) as unknown as ServerMessage;
		relay(big(1));
		for (const kb of [400, 400, 400, 2048, 1]) relay(big(kb));
		await Bun.sleep(5);
		const k = 1024;
		expect(sizes).toEqual([
			[k],
			[400 * k, 400 * k],
			[400 * k],
			[2048 * k],
			[k],
		]);
	});
});
