import { describe, expect, it } from "bun:test";
import { liveBackgroundWorkspaceId } from "./usePageLayerNavigation";

type Hosts = Parameters<typeof liveBackgroundWorkspaceId>[1];

const hosts = (overrides: Partial<Hosts> & { live?: boolean } = {}): Hosts =>
	({
		workspaces: [{ id: "w1" }],
		isReady: true,
		hostsSettled: true,
		cache: { hasLiveTargets: overrides.live ?? true },
		...overrides,
	}) as unknown as Hosts;

describe("liveBackgroundWorkspaceId", () => {
	it("keeps a workspace the loaded list has", () => {
		expect(liveBackgroundWorkspaceId("w1", hosts())).toBe("w1");
	});

	it("drops a workspace a connected host's loaded list lacks", () => {
		expect(liveBackgroundWorkspaceId("gone", hosts())).toBeNull();
	});

	it("keeps it while the list is loading or the host is offline", () => {
		expect(liveBackgroundWorkspaceId("gone", hosts({ isReady: false }))).toBe(
			"gone",
		);
		expect(
			liveBackgroundWorkspaceId("gone", hosts({ hostsSettled: false })),
		).toBe("gone");
		expect(liveBackgroundWorkspaceId("gone", hosts({ live: false }))).toBe(
			"gone",
		);
	});
});
