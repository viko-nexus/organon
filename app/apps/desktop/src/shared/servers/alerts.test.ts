import { describe, expect, test } from "bun:test";
import {
	OFFLINE_AFTER_FAILURES,
	type ServerSnapshot,
	serverAlerts,
} from "./alerts";
import type {
	ServerContainer,
	ServerReading,
	ServerReadResult,
} from "./reading";

const container = (
	name: string,
	patch: Partial<ServerContainer> = {},
): ServerContainer => ({
	name,
	image: "acme/app",
	state: "running",
	health: "healthy",
	exitCode: null,
	status: "Up 1 day (healthy)",
	...patch,
});

const reading = (
	items: ServerContainer[],
	web: { name: string; state: string }[] = [],
): ServerReadResult => ({
	status: "ok",
	readAt: 0,
	reading: {
		hostname: "vm",
		os: null,
		uptimeSeconds: 1,
		cpuCount: 1,
		cpuPercent: 1,
		memory: null,
		swap: null,
		load: null,
		disks: [],
		containers: { state: "ok", items },
		webServices: web,
	} satisfies ServerReading,
});

const down: ServerReadResult = { status: "unreachable", message: "timed out" };

function run(results: ServerReadResult[]) {
	let snapshot: ServerSnapshot | undefined;
	const all: ReturnType<typeof serverAlerts>["alerts"][] = [];
	for (const result of results) {
		const next = serverAlerts(snapshot, result);
		snapshot = next.snapshot;
		all.push(next.alerts);
	}
	return all;
}

describe("serverAlerts", () => {
	test("the first reading is the baseline and raises nothing", () => {
		expect(run([reading([container("api", { health: "unhealthy" })])])).toEqual(
			[[]],
		);
	});

	test("a container that turns unhealthy or restarting, and then recovers", () => {
		expect(
			run([
				reading([container("api"), container("q")]),
				reading([
					container("api", { health: "unhealthy" }),
					container("q", { state: "restarting", health: null }),
				]),
				reading([container("api"), container("q")]),
			]),
		).toEqual([
			[],
			[
				{ kind: "container_failing", name: "api", detail: "unhealthy" },
				{ kind: "container_failing", name: "q", detail: "restarting" },
			],
			[
				{ kind: "container_recovered", name: "api" },
				{ kind: "container_recovered", name: "q" },
			],
		]);
	});

	test("a running container that stops, with its exit code", () => {
		expect(
			run([
				reading([container("api")]),
				reading([
					container("api", { state: "exited", health: null, exitCode: 137 }),
				]),
				reading([
					container("api", { state: "exited", health: null, exitCode: 137 }),
				]),
			]),
		).toEqual([
			[],
			[{ kind: "container_stopped", name: "api", detail: "137" }],
			[],
		]);
	});

	test("a web server unit that stops and comes back", () => {
		expect(
			run([
				reading([], [{ name: "nginx", state: "active" }]),
				reading([], [{ name: "nginx", state: "failed" }]),
				reading([], [{ name: "nginx", state: "active" }]),
			]),
		).toEqual([
			[],
			[{ kind: "web_down", name: "nginx", detail: "failed" }],
			[{ kind: "web_up", name: "nginx" }],
		]);
	});

	test("offline only after several failed readings in a row, then back online", () => {
		const results = [
			reading([]),
			...Array.from({ length: OFFLINE_AFTER_FAILURES }, () => down),
			down,
			reading([]),
		];
		const alerts = run(results);
		expect(alerts.slice(1, OFFLINE_AFTER_FAILURES)).toEqual(
			Array.from({ length: OFFLINE_AFTER_FAILURES - 1 }, () => []),
		);
		expect(alerts[OFFLINE_AFTER_FAILURES]).toEqual([
			{ kind: "offline", detail: "timed out" },
		]);
		expect(alerts[OFFLINE_AFTER_FAILURES + 1]).toEqual([]);
		expect(alerts.at(-1)).toEqual([{ kind: "online" }]);
	});

	test("a server that is down from the start is reported once it has failed enough", () => {
		const alerts = run(
			Array.from({ length: OFFLINE_AFTER_FAILURES }, () => down),
		);
		expect(alerts.at(-1)).toEqual([{ kind: "offline", detail: "timed out" }]);
	});
});
