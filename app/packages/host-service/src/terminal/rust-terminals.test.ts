import { describe, expect, it } from "bun:test";
import { createRustTerminals } from "./rust-terminals";

function fakeHost(answers: Record<string, unknown>, status = 200) {
	const calls: { url: string; body: unknown; auth: string | null }[] = [];
	const fetchImpl = (async (url: string, init: RequestInit) => {
		calls.push({
			url,
			body: JSON.parse(String(init.body)),
			auth: new Headers(init.headers).get("authorization"),
		});
		const action = url.split("/").pop() ?? "";
		return new Response(JSON.stringify(answers[action] ?? { ok: true }), {
			status,
		});
	}) as unknown as typeof fetch;
	const terminals = createRustTerminals(
		{ endpoint: "http://127.0.0.1:1", secret: "s3cret" },
		fetchImpl,
	);
	return { calls, terminals };
}

describe("createRustTerminals", () => {
	it("posts each call to its action with the host secret", async () => {
		const { calls, terminals } = fakeHost({
			create: { terminalId: "t1", status: "active" },
			alive: { alive: true },
			findActive: { binding: null },
		});
		expect(
			await terminals.create({ terminalId: "t1", workspaceId: "w1" }),
		).toEqual({ terminalId: "t1", status: "active" });
		expect(await terminals.alive("t1", "w1")).toBe(true);
		expect(await terminals.findActive("w1", "claude")).toBeUndefined();
		await terminals.portsUpsert("t1", "w1", null);
		expect(calls.map((c) => c.url)).toEqual([
			"http://127.0.0.1:1/next/terminals/create",
			"http://127.0.0.1:1/next/terminals/alive",
			"http://127.0.0.1:1/next/terminals/findActive",
			"http://127.0.0.1:1/next/terminals/portsUpsert",
		]);
		expect(calls.every((c) => c.auth === "Bearer s3cret")).toBe(true);
		expect(calls[3]?.body).toEqual({
			terminalId: "t1",
			workspaceId: "w1",
			pid: null,
		});
	});

	it("returns a failure the way the function here returns one", async () => {
		const failure = {
			kind: "DAEMON_UNAVAILABLE" as const,
			error: "down",
			transient: true,
		};
		const { terminals } = fakeHost({ create: failure, markExited: failure });
		expect(
			await terminals.create({ terminalId: "t1", workspaceId: "w1" }),
		).toEqual(failure);
		await expect(terminals.markExited("t1")).rejects.toThrow("down");
	});

	it("throws when the Rust host refuses the call", async () => {
		const { terminals } = fakeHost({}, 503);
		await expect(terminals.list({})).rejects.toThrow("503");
	});
});
