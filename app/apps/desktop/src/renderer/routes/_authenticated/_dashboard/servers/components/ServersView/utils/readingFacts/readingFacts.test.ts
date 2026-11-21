import { describe, expect, test } from "bun:test";
import type { ServerReading } from "shared/servers";
import { readingFacts } from "./readingFacts";

const reading: ServerReading = {
	hostname: "vm",
	os: "Ubuntu 24.04 LTS",
	uptimeSeconds: 16 * 3600,
	cpuCount: 2,
	cpuPercent: 4,
	memory: { totalKb: 100, usedKb: 10, percent: 10 },
	swap: null,
	load: [9.27, 11.3, 12.25],
	disks: [{ mount: "/", type: "ext4", sizeKb: 10, usedKb: 5, percent: 51 }],
};

describe("readingFacts", () => {
	test("puts the OS, usage, load per CPU count and uptime on one line", () => {
		expect(readingFacts(reading)).toBe(
			"Ubuntu 24.04 LTS · CPU 4% · RAM 10% · / 51% · load 9.27 11.30 12.25 (1, 5, 15 min) on 2 CPU · up 16 h",
		);
	});

	test("leaves out what was not read", () => {
		expect(
			readingFacts({ ...reading, os: null, load: null, uptimeSeconds: null }),
		).toBe("CPU 4% · RAM 10% · / 51%");
	});
});
