import type { FrontDoorConfig } from "../../chat-agents";

/** The pull request runtime the Rust host runs in front of this one (phase 13 wave 6-4c-2). */
export interface RustPullRequests {
	/** Reads the workspaces' refs again and looks their pull requests up; resolves when done. */
	refresh(workspaceIds: string[]): Promise<void>;
	/** A workspace this host made, synced at once instead of at the next sweep. */
	created(workspaceId: string): Promise<void>;
}

const REFRESH_LIMIT_MS = 60_000;

export function createRustPullRequests(
	{ endpoint, secret }: FrontDoorConfig,
	fetchImpl: typeof fetch = fetch,
): RustPullRequests {
	const call = async (action: string, workspaceIds: string[]) => {
		const response = await fetchImpl(
			`${endpoint}/next/pull-requests/${action}`,
			{
				method: "POST",
				headers: {
					authorization: `Bearer ${secret}`,
					"content-type": "application/json",
				},
				body: JSON.stringify({ workspaceIds }),
				// A pull request write waits on the refresh; a stuck Rust host must not hold it.
				signal: AbortSignal.timeout(REFRESH_LIMIT_MS),
			},
		);
		if (!response.ok) {
			throw new Error(
				`The Rust host answered ${response.status} to pull request ${action}`,
			);
		}
	};
	return {
		refresh: (workspaceIds) => call("refresh", workspaceIds),
		created: (workspaceId) => call("created", [workspaceId]),
	};
}
