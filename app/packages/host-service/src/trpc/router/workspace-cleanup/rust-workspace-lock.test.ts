import { afterEach, describe, expect, it } from "bun:test";
import type { HostServiceContext } from "../../../types";
import { createRustWorkspaceLock } from "./rust-workspace-lock";
import {
	claimWorkspaceRestore,
	destroyWorkspace,
	rustLockTiming,
	setRustWorkspaceLock,
} from "./workspace-cleanup";

afterEach(() => setRustWorkspaceLock(null));

describe("createRustWorkspaceLock", () => {
	it("claims and releases at the Rust host's /next/workspace-lock", async () => {
		const sent: { url: string; auth: string | null; body: unknown }[] = [];
		const answers = [{ claimed: false, busy: "restore" }, { released: true }];
		const fetchImpl = (async (url: string, init: RequestInit) => {
			sent.push({
				url,
				auth: new Headers(init.headers).get("authorization"),
				body: JSON.parse(String(init.body)),
			});
			return Response.json({ result: { data: answers.shift() } });
		}) as unknown as typeof fetch;
		const lock = createRustWorkspaceLock(
			{ endpoint: "http://rust", secret: "s" },
			fetchImpl,
		);
		expect(await lock.claim("w1", "c1", "delete")).toEqual({
			claimed: false,
			busy: "restore",
		});
		expect(await lock.release("w1", "c1")).toBe(true);
		expect(sent).toEqual([
			{
				url: "http://rust/next/workspace-lock",
				auth: "Bearer s",
				body: {
					action: "claim",
					workspaceId: "w1",
					claim: "c1",
					kind: "delete",
				},
			},
			{
				url: "http://rust/next/workspace-lock",
				auth: "Bearer s",
				body: { action: "release", workspaceId: "w1", claim: "c1" },
			},
		]);
	});

	it("sends a claim whose answer was lost once more with the same id", async () => {
		const claims: unknown[] = [];
		const fetchImpl = (async (_url: string, init: RequestInit) => {
			claims.push(JSON.parse(String(init.body)).claim);
			if (claims.length === 1) {
				throw new DOMException("The operation timed out.", "TimeoutError");
			}
			return Response.json({ result: { data: { claimed: true } } });
		}) as unknown as typeof fetch;
		const lock = createRustWorkspaceLock(
			{ endpoint: "http://rust", secret: "s" },
			fetchImpl,
		);
		expect(await lock.claim("w1", "c1", "delete")).toEqual({ claimed: true });
		expect(claims).toEqual(["c1", "c1"]);
	});
});

describe("setRustWorkspaceLock", () => {
	it("sends the release after a renew that is still on its way", async () => {
		const before = rustLockTiming.renewMs;
		rustLockTiming.renewMs = 5;
		const calls: string[] = [];
		let answerRenew = () => {};
		let claims = 0;
		setRustWorkspaceLock({
			claim: async () => {
				claims++;
				if (claims === 1) return { claimed: true };
				calls.push("renew sent");
				await new Promise<void>((resolve) => {
					answerRenew = resolve;
				});
				calls.push("renew answered");
				return { claimed: true };
			},
			release: async () => {
				calls.push("release");
				return true;
			},
		});
		try {
			const release = await claimWorkspaceRestore("w-slow");
			while (claims < 2) await new Promise((resolve) => setTimeout(resolve, 2));
			release?.();
			await new Promise((resolve) => setTimeout(resolve, 20));
			expect(calls).toEqual(["renew sent"]);
			answerRenew();
			await new Promise((resolve) => setTimeout(resolve, 5));
			expect(calls).toEqual(["renew sent", "renew answered", "release"]);
		} finally {
			rustLockTiming.renewMs = before;
		}
	});

	it("claims a held guard again with its own id until it is released", async () => {
		const before = rustLockTiming.renewMs;
		rustLockTiming.renewMs = 5;
		const claims: string[] = [];
		setRustWorkspaceLock({
			claim: async (_workspaceId, claim) => {
				claims.push(claim);
				return { claimed: true };
			},
			release: async () => true,
		});
		try {
			const release = await claimWorkspaceRestore("w-renew");
			await new Promise((resolve) => setTimeout(resolve, 40));
			release?.();
			const renewed = claims.length;
			expect(renewed).toBeGreaterThan(2);
			expect(new Set(claims).size).toBe(1);
			await new Promise((resolve) => setTimeout(resolve, 20));
			expect(claims.length).toBe(renewed);
		} finally {
			rustLockTiming.renewMs = before;
		}
	});

	it("makes this process's deletes and restores claim at the Rust host", async () => {
		const calls: string[] = [];
		let busy: "delete" | null = null;
		setRustWorkspaceLock({
			claim: async (workspaceId, claim, kind) => {
				calls.push(`claim ${workspaceId} ${kind} ${claim.length}`);
				return busy ? { claimed: false, busy } : { claimed: true };
			},
			release: async (workspaceId) => {
				calls.push(`release ${workspaceId}`);
				return true;
			},
		});
		const release = await claimWorkspaceRestore("w-rust");
		expect(release).not.toBeNull();
		release?.();
		await Promise.resolve();
		busy = "delete";
		expect(await claimWorkspaceRestore("w-rust")).toBeNull();
		await expect(
			destroyWorkspace({} as HostServiceContext, {
				workspaceId: "w-rust",
				deleteBranch: false,
				force: false,
				teardownMode: "skip",
			}),
		).rejects.toMatchObject({
			code: "CONFLICT",
			message: "Deletion already in progress for this workspace",
		});
		expect(calls).toEqual([
			"claim w-rust restore 36",
			"release w-rust",
			"claim w-rust restore 36",
			"claim w-rust delete 36",
		]);
	});
});
