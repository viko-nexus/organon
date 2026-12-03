import { describe, expect, test } from "bun:test";
import { dropCloudDefaults } from "./v2-workspace-create-defaults";

describe("dropCloudDefaults", () => {
	test("drops the cloud choices and keeps the device's project", () => {
		expect(
			dropCloudDefaults({
				lastProjectId: "p1",
				lastHostId: "host-1",
				lastProjectChoice: {
					device: { kind: "project", projectId: "p1" },
					cloud: { kind: "project", projectId: "repo-stand-in" },
				},
				cloudChoices: { p1: { environmentId: "env-1", usedAt: 1 } },
			}),
		).toEqual({
			lastProjectId: "p1",
			lastHostId: "host-1",
			lastProjectChoice: { device: { kind: "project", projectId: "p1" } },
		});
	});

	test("a profile with only a cloud choice keeps none", () => {
		expect(
			dropCloudDefaults({ lastProjectChoice: { cloud: { kind: "none" } } }),
		).toEqual({ lastProjectChoice: {} });
	});
});
