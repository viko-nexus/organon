import { describe, expect, test } from "bun:test";
import type { ServerReading } from "shared/servers";
import { serverSpec } from "./serverSpec";

const reading: ServerReading = {
	hostname: "vm",
	os: null,
	uptimeSeconds: null,
	cpuCount: 8,
	cpuPercent: 10,
	memory: { totalKb: 16 * 1024 * 1024, usedKb: 0, percent: 0 },
	swap: null,
	load: null,
	disks: [
		{
			mount: "/",
			type: "ext4",
			sizeKb: 150 * 1024 * 1024,
			usedKb: 0,
			availableKb: 150 * 1024 * 1024,
			percent: 0,
		},
		{
			mount: "/data",
			type: "xfs",
			sizeKb: 50 * 1024 * 1024,
			usedKb: 0,
			availableKb: 50 * 1024 * 1024,
			percent: 0,
		},
	],
	containers: null,
	webServices: null,
};

describe("serverSpec", () => {
	test("sums the CPUs, RAM and every disk", () => {
		expect(serverSpec(reading)).toBe("8 CPU · 16 GB RAM · 200 GB disk");
	});

	test("rounds RAM a kernel reports below its size, and shows TB", () => {
		expect(
			serverSpec({
				...reading,
				memory: { totalKb: 8_131_000, usedKb: 0, percent: 0 },
				disks: [
					{
						mount: "/",
						type: "ext4",
						sizeKb: 1.5 * 1024 ** 3,
						usedKb: 0,
						availableKb: 1.5 * 1024 ** 3,
						percent: 0,
					},
				],
			}),
		).toBe("8 CPU · 7.8 GB RAM · 1.5 TB disk");
	});

	test("leaves out what was not read", () => {
		expect(
			serverSpec({ ...reading, cpuCount: null, memory: null, disks: [] }),
		).toBe("");
	});
});
