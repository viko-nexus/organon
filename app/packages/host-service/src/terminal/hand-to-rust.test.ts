import { afterEach, describe, expect, it } from "bun:test";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { HostDb } from "../db";
import { runTeardown } from "../runtime/teardown/teardown";
import { TerminalAgentStore } from "../terminal-agents";
import { handTerminalsToRust } from "./hand-to-rust";
import {
	createRustTerminals,
	type RustTerminals,
	rustTerminals,
	useRustTerminals,
} from "./rust-terminals";
import {
	disposeSessionsByWorkspaceId,
	isAgentTerminalAlive,
} from "./terminal";

/** A Rust host that records each call and answers from `answers`. */
function fakeRust(answers: Record<string, unknown> = {}) {
	const calls: { action: string; body: Record<string, unknown> }[] = [];
	const fetchImpl = (async (url: string, init: RequestInit) => {
		const action = url.split("/").pop() ?? "";
		calls.push({ action, body: JSON.parse(String(init.body)) });
		return new Response(JSON.stringify(answers[action] ?? { ok: true }));
	}) as unknown as typeof fetch;
	const rust = createRustTerminals(
		{ endpoint: "http://127.0.0.1:1", secret: "s" },
		fetchImpl,
	);
	return { rust, calls, actions: () => calls.map((c) => c.action) };
}

const settle = () => new Promise((resolve) => setTimeout(resolve, 0));

afterEach(() => useRustTerminals(null));

describe("handTerminalsToRust", () => {
	function setup(answers: Record<string, unknown> = {}) {
		const fake = fakeRust(answers);
		const store = new TerminalAgentStore();
		const ports = {
			upsertSession: () => {
				throw new Error("the scanner here must not run");
			},
			unregisterSession: () => {
				throw new Error("the scanner here must not run");
			},
			checkOutputForHint: () => {
				throw new Error("the scanner here must not run");
			},
		};
		const chatTerminals = new Set(["c1"]);
		handTerminalsToRust({ rust: fake.rust, store, ports, chatTerminals });
		return { ...fake, store, ports };
	}

	it("sends the store's terminal writes to the Rust host, in order", async () => {
		const { store, actions, calls } = setup();
		store.recordEvent({
			terminalId: "t1",
			workspaceId: "w1",
			eventType: "Start",
			agentId: "claude",
			launchId: "l-1",
			occurredAt: 1,
		});
		store.markTerminalDisposed("t1");
		store.markTerminalExited("t2");
		await settle();
		await rustTerminals()?.list({});
		expect(actions()).toEqual([
			"recordEvent",
			"markDisposed",
			"markExited",
			"list",
		]);
		expect(calls[0]?.body.launchId).toBe("l-1");
		// The copy comes back over the bridge, not from here.
		expect(store.get("t1")).toBeUndefined();
	});

	it("keeps the chats here and copies them there", async () => {
		const { store, actions, calls } = setup();
		store.recordChatEvent({
			terminalId: "c1",
			workspaceId: "w1",
			eventType: "Start",
			agentId: "claude",
			chatSessionId: "chat-1",
			occurredAt: 1,
		});
		store.updateChat("c1", { queuedPrompts: 2 });
		store.endChat("c1");
		await settle();
		await rustTerminals()?.list({});
		expect(actions()).toEqual([
			"recordEvent",
			"updateChat",
			"endChat",
			"list",
		]);
		expect(calls[0]?.body.chatSessionId).toBe("chat-1");
		expect(store.getChat("c1")).toBeUndefined();
	});

	it("watches the chats' ports there", async () => {
		const { ports, actions, calls } = setup();
		ports.upsertSession("c1", "w1", 42);
		ports.checkOutputForHint("c1", "listening on :3000");
		ports.unregisterSession("c1");
		await settle();
		await rustTerminals()?.list({});
		expect(actions()).toEqual([
			"portsChat",
			"portsUpsert",
			"portsHint",
			"portsUnregister",
			"list",
		]);
		expect(calls[0]?.body).toEqual({ terminalId: "c1", chat: true });
		expect(calls[1]?.body).toEqual({
			terminalId: "c1",
			workspaceId: "w1",
			pid: 42,
		});
	});

	it("answers the terminal functions from the Rust host", async () => {
		setup({
			alive: { alive: true },
			disposeWorkspace: { terminated: 2, failed: 0 },
		});
		const db = {} as HostDb;
		expect(
			await isAgentTerminalAlive({ terminalId: "t1", workspaceId: "w1", db }),
		).toBe(true);
		expect(await disposeSessionsByWorkspaceId("w1", db)).toEqual({
			terminated: 2,
			failed: 0,
		});
	});
});

describe("runTeardown on the Rust host", () => {
	function sandbox() {
		const root = mkdtempSync(join(tmpdir(), "host-service-rust-teardown-"));
		const repoPath = join(root, "repo");
		const appHomeDir = join(root, "home");
		mkdirSync(join(repoPath, ".organon"), { recursive: true });
		mkdirSync(appHomeDir, { recursive: true });
		writeFileSync(
			join(repoPath, ".organon", "config.json"),
			JSON.stringify({ teardown: ["echo bye"] }),
		);
		return {
			options: {
				db: {} as HostDb,
				workspaceId: "w1",
				worktreePath: join(repoPath, ".worktrees", "feature"),
				repoPath,
				projectId: "p1",
				appHomeDir,
				timeoutMs: 50,
			},
			cleanup: () => rmSync(root, { recursive: true, force: true }),
		};
	}

	it("runs the command in a Rust terminal and reads its end", async () => {
		const box = sandbox();
		try {
			const ok = fakeRust({
				run: { exitCode: 0, signal: null, timedOut: false, output: "bye\n" },
			});
			useRustTerminals(ok.rust);
			expect(await runTeardown(box.options)).toEqual({
				status: "ok",
				output: "bye\n",
			});
			expect(ok.calls[0]?.body).toMatchObject({
				workspaceId: "w1",
				initialCommand: "exec bash -c 'echo bye'",
				timeoutMs: 50,
			});

			const slow = fakeRust({
				run: { exitCode: null, signal: null, timedOut: true, output: "..." },
			});
			useRustTerminals(slow.rust);
			expect(await runTeardown(box.options)).toEqual({
				status: "failed",
				exitCode: null,
				signal: null,
				timedOut: true,
				outputTail: "...\n[teardown timed out after 50ms]\n",
			});

			const down = fakeRust({
				run: { kind: "DAEMON_UNAVAILABLE", error: "down" },
			});
			useRustTerminals(down.rust as RustTerminals);
			expect(await runTeardown(box.options)).toMatchObject({
				status: "failed",
				outputTail: "Failed to start teardown session: down",
			});
		} finally {
			box.cleanup();
		}
	});
});
