import { describe, expect, it, mock } from "bun:test";
import { createRustHostChats } from "./rustHostChats";

function setup(status: number, answer: unknown) {
	const fetchImpl = mock(async (_url: string, _init: RequestInit) =>
		Response.json(answer, { status }),
	);
	const chats = createRustHostChats(
		{ endpoint: "http://127.0.0.1:1", secret: "s3cret" },
		fetchImpl as unknown as typeof fetch,
	);
	return { chats, fetchImpl };
}

describe("createRustHostChats", () => {
	it("sends a message through the front door with the host's secret", async () => {
		const { chats, fetchImpl } = setup(200, {
			result: { data: { json: { itemId: "i", queued: false } } },
		});
		const message = {
			workspaceId: "ws-1",
			sessionId: "rust:1",
			prompt: "Fix the heading",
		};
		await chats.send(message);
		const [url, init] = fetchImpl.mock.calls[0] ?? [];
		expect(url).toBe("http://127.0.0.1:1/trpc/sessions.send");
		expect(init?.method).toBe("POST");
		expect(new Headers(init?.headers).get("authorization")).toBe(
			"Bearer s3cret",
		);
		expect(JSON.parse(String(init?.body))).toEqual({ json: message });
	});

	it("says why the Rust host refused a message", async () => {
		const { chats } = setup(409, {
			error: { json: { message: "This chat is closed.", code: -32009 } },
		});
		await expect(
			chats.send({ workspaceId: "ws-1", sessionId: "rust:1", prompt: "hi" }),
		).rejects.toThrow("This chat is closed.");
	});

	it("leaves a chat the Rust host does not take to this host", async () => {
		const start = {
			commandId: "00000001-1234-4234-8234-123456789abc",
			workspaceId: "ws-1",
			harness: "claude-acp",
		};
		const { chats, fetchImpl } = setup(200, null);
		expect(await chats.create(start)).toBeNull();
		expect(fetchImpl.mock.calls[0]?.[0]).toBe(
			"http://127.0.0.1:1/next/chats/create",
		);
		expect(await setup(404, "404 Not Found").chats.create(start)).toBeNull();
		const created = { sessionId: "rust:1", terminalId: "t1" };
		expect(await setup(200, created).chats.create(start)).toEqual(created);
		await expect(
			setup(409, { error: { message: "No room" } }).chats.create(start),
		).rejects.toThrow("No room");
	});

	it("lists the chats a restart cut off", async () => {
		const waiting = [{ sessionId: "rust:1", workspaceId: "ws-1", title: null }];
		expect(await setup(200, waiting).chats.cutOff()).toEqual(waiting);
		expect(await setup(200, { resumed: 2 }).chats.resumeCutOff()).toBe(2);
	});

	it("reads a front door that runs no chats as none waiting", async () => {
		const { chats } = setup(404, "404 Not Found");
		expect(await chats.cutOff()).toEqual([]);
		expect(await chats.resumeCutOff()).toBe(0);
		await chats.keepCutOffPaused();
		await expect(
			chats.send({ workspaceId: "ws-1", sessionId: "rust:1", prompt: "hi" }),
		).rejects.toThrow("404");
	});
});
