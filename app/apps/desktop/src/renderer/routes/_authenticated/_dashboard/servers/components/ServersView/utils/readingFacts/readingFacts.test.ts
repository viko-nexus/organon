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
	disks: [
		{
			mount: "/",
			type: "ext4",
			sizeKb: 10,
			usedKb: 5,
			availableKb: 5,
			percent: 51,
		},
	],
	containers: null,
	webServices: null,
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

	test("adds the containers, naming the failing ones", () => {
		const item = {
			name: "api",
			image: "acme/api",
			state: "running" as const,
			health: "healthy" as const,
			exitCode: null,
			status: "Up 3 weeks (healthy)",
			restartedRecently: false,
			restartCount: null,
			startedAt: null,
		};
		expect(
			readingFacts({
				...reading,
				os: null,
				load: null,
				uptimeSeconds: null,
				containers: {
					state: "ok",
					items: [
						item,
						{ ...item, name: "worker", health: "unhealthy" },
						{
							...item,
							name: "job",
							state: "exited",
							health: null,
							exitCode: 0,
						},
					],
				},
			}),
		).toBe(
			"CPU 4% · RAM 10% · / 51% · 3 containers: 2 running, 1 exited, failing: worker",
		);
		expect(
			readingFacts({
				...reading,
				os: null,
				load: null,
				uptimeSeconds: null,
				containers: { state: "denied", message: "permission denied" },
			}),
		).toBe("CPU 4% · RAM 10% · / 51% · Docker not readable by this SSH user");
	});
});
