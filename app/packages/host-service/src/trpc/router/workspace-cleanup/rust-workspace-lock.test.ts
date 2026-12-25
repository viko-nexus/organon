import { afterEach, describe, expect, it } from "bun:test";
import type { HostServiceContext } from "../../../types";
import { createRustWorkspaceLock } from "./rust-workspace-lock";
import {
	claimWorkspaceRestore,
	destroyWorkspace,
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
});

describe("setRustWorkspaceLock", () => {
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
