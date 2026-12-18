import { describe, expect, it, mock } from "bun:test";
import { createRustPullRequests } from "./rust-pull-requests";

describe("createRustPullRequests", () => {
	it("posts to the front door with the host's secret and fails on a refusal", async () => {
		const fetchImpl = mock(async (_url: string, _init: RequestInit) =>
			Response.json({ ok: true }),
		);
		const rust = createRustPullRequests(
			{ endpoint: "http://127.0.0.1:1", secret: "s3cret" },
			fetchImpl as unknown as typeof fetch,
		);
		await rust.refresh(["w1", "w2"]);
		await rust.created("w3");
		const calls = fetchImpl.mock.calls.map(([url, init]) => [
			url,
			new Headers(init?.headers).get("authorization"),
			JSON.parse(String(init?.body)),
		]);
		expect(calls).toEqual([
			[
				"http://127.0.0.1:1/next/pull-requests/refresh",
				"Bearer s3cret",
				{ workspaceIds: ["w1", "w2"] },
			],
			[
				"http://127.0.0.1:1/next/pull-requests/created",
				"Bearer s3cret",
				{ workspaceIds: ["w3"] },
			],
		]);

		const refused = createRustPullRequests(
			{ endpoint: "http://127.0.0.1:1", secret: "s3cret" },
			(async () =>
				new Response(null, { status: 404 })) as unknown as typeof fetch,
		);
		await expect(refused.refresh(["w1"])).rejects.toThrow("404");
	});
});
