import { z } from "zod";
import type { FrontDoorConfig } from "../../../chat-v3";
import type { RustWorkspaceLock } from "./workspace-cleanup";

const LOCK_CALL_MS = 10_000;

const claimedSchema = z.object({
	result: z.object({
		data: z.union([
			z.object({ claimed: z.literal(true) }),
			z.object({
				claimed: z.literal(false),
				busy: z.enum(["delete", "restore"]),
			}),
		]),
	}),
});
const releasedSchema = z.object({
	result: z.object({ data: z.object({ released: z.boolean() }) }),
});

/** The delete and restore guard the Rust host holds in front of this one (phase 13 step 7-12). */
export function createRustWorkspaceLock(
	{ endpoint, secret }: FrontDoorConfig,
	fetchImpl: typeof fetch = fetch,
): RustWorkspaceLock {
	const call = async (body: Record<string, string>): Promise<unknown> => {
		const response = await fetchImpl(`${endpoint}/next/workspace-lock`, {
			method: "POST",
			headers: {
				authorization: `Bearer ${secret}`,
				"content-type": "application/json",
			},
			body: JSON.stringify(body),
			signal: AbortSignal.timeout(LOCK_CALL_MS),
		});
		if (!response.ok) {
			throw new Error(
				`The Rust host answered ${response.status} to the workspace guard`,
			);
		}
		return response.json();
	};
	return {
		claim: async (workspaceId, claim, kind) =>
			claimedSchema.parse(
				await call({ action: "claim", workspaceId, claim, kind }),
			).result.data,
		release: async (workspaceId, claim) =>
			releasedSchema.parse(
				await call({ action: "release", workspaceId, claim }),
			).result.data.released,
	};
}
