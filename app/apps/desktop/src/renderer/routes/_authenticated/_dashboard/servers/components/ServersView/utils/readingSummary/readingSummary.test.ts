import { describe, expect, test } from "bun:test";
import type { ServerReading } from "shared/servers";
import { readingSummary } from "./readingSummary";

const base: ServerReading = {
	hostname: "vm",
	os: null,
	uptimeSeconds: null,
	cpuCount: 8,
	cpuPercent: 54,
	memory: { totalKb: 100, usedKb: 52, percent: 52 },
	swap: null,
	load: null,
	disks: [
		{
			mount: "/",
			type: "ext4",
			sizeKb: 10,
			usedKb: 6,
			availableKb: 4,
			percent: 67,
		},
		{
			mount: "/data",
			type: "xfs",
			sizeKb: 10,
			usedKb: 9,
			availableKb: 1,
			percent: 91,
		},
	],
	containers: null,
	webServices: null,
};

describe("readingSummary", () => {
	test("names CPU, RAM and the fullest disk", () => {
		expect(readingSummary(base)).toBe("CPU 54% · RAM 52% · /data 91%");
	});

	test("leaves out what was not read", () => {
		expect(
			readingSummary({ ...base, cpuPercent: null, memory: null, disks: [] }),
		).toBe("");
	});
});
