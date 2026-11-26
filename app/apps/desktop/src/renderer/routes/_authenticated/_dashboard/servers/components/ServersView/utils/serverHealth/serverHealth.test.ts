import { describe, expect, test } from "bun:test";
import type { ServerContainer } from "shared/servers";
import { serverHealth } from "./serverHealth";

const reading = {
	hostname: "box",
	os: null,
	uptimeSeconds: 100,
	cpuCount: 2,
	cpuPercent: 10,
	memory: { totalKb: 100, usedKb: 50, percent: 50 },
	swap: null,
	load: [0.1, 0.1, 0.1] as [number, number, number],
	disks: [
		{
			mount: "/",
			type: "ext4",
			sizeKb: 100,
			usedKb: 40,
			availableKb: 60,
			percent: 40,
		},
	],
	containers: null,
	webServices: null,
};

const container: ServerContainer = {
	name: "api",
	image: "acme/api",
	state: "running",
	health: "healthy",
	exitCode: null,
	status: "Up 3 weeks (healthy)",
	restartedRecently: false,
	restartCount: null,
	startedAt: null,
};

describe("serverHealth", () => {
	test("warns when the 15-minute load passes twice the cores, critical past four times", () => {
		const withLoad = (load15: number) =>
			serverHealth({
				status: "ok",
				readAt: 0,
				reading: { ...reading, load: [load15, load15, load15] },
			});
		expect(withLoad(3.9)).toBe("ok");
		expect(withLoad(4.1)).toBe("warning");
		expect(withLoad(11.7)).toBe("critical");
	});

	test("ignores the load when the core count is unknown", () => {
		expect(
			serverHealth({
				status: "ok",
				readAt: 0,
				reading: { ...reading, cpuCount: null, load: [50, 50, 50] },
			}),
		).toBe("ok");
	});

	test("is fine when memory and every disk are below the warning line", () => {
		expect(serverHealth({ status: "ok", reading, readAt: 0 })).toBe("ok");
	});

	test("warns at 90% memory or disk, and is critical at 98%", () => {
		expect(
			serverHealth({
				status: "ok",
				readAt: 0,
				reading: {
					...reading,
					memory: { totalKb: 100, usedKb: 91, percent: 91 },
				},
			}),
		).toBe("warning");
		expect(
			serverHealth({
				status: "ok",
				readAt: 0,
				reading: {
					...reading,
					disks: [
						{
							mount: "/",
							type: "ext4",
							sizeKb: 100,
							usedKb: 99,
							availableKb: 1,
							percent: 99,
						},
					],
				},
			}),
		).toBe("critical");
	});

	test("a server that needs the owner, or cannot be reached, says so", () => {
		expect(serverHealth({ status: "needs_key", message: "" })).toBe(
			"attention",
		);
		expect(serverHealth({ status: "host_key_unknown", message: "" })).toBe(
			"attention",
		);
		expect(serverHealth({ status: "host_key_changed", message: "" })).toBe(
			"critical",
		);
		expect(serverHealth({ status: "unreachable", message: "" })).toBe(
			"critical",
		);
		expect(serverHealth(undefined)).toBe("unknown");
	});

	test("warns when a container is unhealthy or restarting, not when one has exited", () => {
		const withContainers = (items: ServerContainer[]) => ({
			status: "ok" as const,
			readAt: 0,
			reading: { ...reading, containers: { state: "ok" as const, items } },
		});
		expect(
			serverHealth(
				withContainers([
					container,
					{ ...container, state: "exited", health: null, exitCode: 137 },
				]),
			),
		).toBe("ok");
		expect(
			serverHealth(withContainers([{ ...container, health: "unhealthy" }])),
		).toBe("warning");
		expect(
			serverHealth(
				withContainers([{ ...container, state: "restarting", health: null }]),
			),
		).toBe("warning");
		expect(
			serverHealth(
				withContainers([
					{
						...container,
						health: "starting",
						status: "Up 10 seconds (health: starting)",
						restartedRecently: true,
					},
				]),
			),
		).toBe("warning");
	});

	test("warns when a web server unit has failed", () => {
		const withWeb = (state: string) => ({
			status: "ok" as const,
			readAt: 0,
			reading: { ...reading, webServices: [{ name: "nginx", state }] },
		});
		expect(serverHealth(withWeb("active"))).toBe("ok");
		expect(serverHealth(withWeb("inactive"))).toBe("ok");
		expect(serverHealth(withWeb("failed"))).toBe("warning");
	});
});
