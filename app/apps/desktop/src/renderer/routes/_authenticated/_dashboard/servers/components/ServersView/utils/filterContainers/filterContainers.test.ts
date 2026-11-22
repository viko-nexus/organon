import { describe, expect, test } from "bun:test";
import type { ServerContainer } from "shared/servers";
import { filterContainers } from "./filterContainers";

const item = (name: string, image: string): ServerContainer => ({
	name,
	image,
	state: "running",
	health: null,
	exitCode: null,
	status: "Up 1 day",
	restartedRecently: false,
	restartCount: null,
	startedAt: null,
});

const items = [
	item("birt-v5-us-prod", "birt-v5:ff641a"),
	item("baserow", "baserow/baserow:2.3.3"),
	item("elastic-logstash-1", "elastcdocker/logstash:8.13.2"),
];

describe("filterContainers", () => {
	test("matches the name or the image, ignoring case", () => {
		expect(filterContainers(items, "US-PROD").map((c) => c.name)).toEqual([
			"birt-v5-us-prod",
		]);
		expect(filterContainers(items, "logstash").map((c) => c.name)).toEqual([
			"elastic-logstash-1",
		]);
	});

	test("an empty search keeps every container", () => {
		expect(filterContainers(items, "  ")).toHaveLength(3);
	});
});
