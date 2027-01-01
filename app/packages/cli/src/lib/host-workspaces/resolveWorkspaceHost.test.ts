import { describe, expect, it } from "bun:test";
import { getHostId } from "@organon/shared/host-info";
import { resolveWorkspaceHost } from "./resolveWorkspaceHost";

describe("resolveWorkspaceHost", () => {
	it("keeps a real host id", async () => {
		expect(await resolveWorkspaceHost({ host: "host-1" })).toBe("host-1");
	});

	it("defaults to this machine without --host or --local", async () => {
		expect(await resolveWorkspaceHost({})).toBe(getHostId());
	});

	it("refuses --host with --local", async () => {
		await expect(
			resolveWorkspaceHost({ host: "host-1", local: true }),
		).rejects.toThrow("Pass either --host or --local, not both");
	});
});
