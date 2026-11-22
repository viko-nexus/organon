import { describe, expect, test } from "bun:test";
import {
	DEFAULT_SERVERS_SETTINGS,
	type ServerAlert,
	type ServerReadResult,
	type ServersSettings,
} from "shared/servers";
import { createServersMonitor } from "./servers-monitor";

function ok(running: boolean): ServerReadResult {
	return {
		status: "ok",
		readAt: 0,
		reading: {
			hostname: null,
			os: null,
			uptimeSeconds: null,
			cpuCount: null,
			cpuPercent: null,
			memory: null,
			swap: null,
			load: null,
			disks: [],
			containers: {
				state: "ok",
				items: [
					{
						name: "api",
						image: "acme/api",
						state: running ? "running" : "exited",
						health: null,
						exitCode: running ? null : 1,
						status: "",
						restartedRecently: false,
						restartCount: null,
						startedAt: null,
					},
				],
			},
			webServices: [],
		},
	};
}

function monitor(
	settings: ServersSettings,
	results: Record<string, ServerReadResult[]>,
) {
	const readings: string[] = [];
	const alerts: Array<[string, ServerAlert[]]> = [];
	const m = createServersMonitor({
		settings: () => settings,
		listAliases: async () => Object.keys(results),
		read: async (alias) => results[alias]?.shift() ?? ok(true),
		onReading: (alias) => readings.push(alias),
		onAlerts: (alias, list) => alerts.push([alias, list]),
	});
	return { m, readings, alerts };
}

describe("createServersMonitor", () => {
	test("reads the shown servers and reports what changed", async () => {
		const { m, readings, alerts } = monitor(
			{ ...DEFAULT_SERVERS_SETTINGS, enabled: true, hidden: ["b"] },
			{ a: [ok(true), ok(false)], b: [ok(true), ok(false)] },
		);
		await m.tick();
		await m.tick();
		expect(readings).toEqual(["a", "a"]);
		expect(alerts).toEqual([
			["a", [{ kind: "container_stopped", name: "api", detail: "1" }]],
		]);
	});

	test("does nothing while Servers or its alerts are off", async () => {
		for (const settings of [
			{ ...DEFAULT_SERVERS_SETTINGS, enabled: false },
			{ ...DEFAULT_SERVERS_SETTINGS, enabled: true, alerts: false },
		]) {
			const { m, readings } = monitor(settings, { a: [ok(true)] });
			await m.tick();
			expect(readings).toEqual([]);
		}
	});
});
