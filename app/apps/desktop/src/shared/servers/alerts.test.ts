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
	restartedRecently: false,
	restartCount: null,
	startedAt: null,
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
				reading([container("api"), container("q")]),
			]),
		).toEqual([
			[],
			[
				{ kind: "container_failing", name: "api", detail: "unhealthy" },
				{ kind: "container_failing", name: "q", detail: "restarting" },
			],
			[],
			[
				{ kind: "container_recovered", name: "api" },
				{ kind: "container_recovered", name: "q" },
			],
		]);
	});

	test("a container in a restart loop stays failing between restarts", () => {
		const restarting = container("ls", { state: "restarting", health: null });
		const justUp = container("ls", {
			health: "starting",
			status: "Up 10 seconds (health: starting)",
			restartedRecently: true,
		});
		expect(
			run([
				reading([container("ls")]),
				reading([justUp]),
				reading([restarting]),
				reading([justUp]),
				reading([container("ls")]),
				reading([restarting]),
			]),
		).toEqual([
			[],
			[{ kind: "container_failing", name: "ls", detail: "restarting" }],
			[],
			[],
			[],
			[],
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

describe("serverAlerts for RAM and disk", () => {
	const usage = (
		ram: number,
		disks: Record<string, number>,
	): ServerReadResult => {
		const base = reading([]);
		if (base.status !== "ok") throw new Error("expected ok");
		return {
			...base,
			reading: {
				...base.reading,
				memory: { totalKb: 100, usedKb: ram, percent: ram },
				disks: Object.entries(disks).map(([mount, percent]) => ({
					mount,
					type: "ext4",
					sizeKb: 100,
					usedKb: percent,
					availableKb: 100 - percent,
					percent,
				})),
			},
		};
	};

	test("warns at 90%, is critical at 98%, and says so once per rise", () => {
		expect(
			run([
				usage(50, { "/": 50 }),
				usage(91, { "/": 50 }),
				usage(93, { "/": 50 }),
				usage(99, { "/": 99 }),
			]),
		).toEqual([
			[],
			[{ kind: "usage_high", name: "RAM", level: "warning", percent: 91 }],
			[],
			[
				{ kind: "usage_high", name: "RAM", level: "critical", percent: 99 },
				{ kind: "usage_high", name: "/", level: "critical", percent: 99 },
			],
		]);
	});

	test("recovers only below the clear line, so a value near the line does not flap", () => {
		expect(
			run([
				usage(50, { "/data": 50 }),
				usage(50, { "/data": 92 }),
				usage(50, { "/data": 85 }),
				usage(50, { "/data": 91 }),
				usage(50, { "/data": 79 }),
			]),
		).toEqual([
			[],
			[{ kind: "usage_high", name: "/data", level: "warning", percent: 92 }],
			[],
			[],
			[{ kind: "usage_ok", name: "/data", percent: 79 }],
		]);
	});

	test("RAM clears below 85%", () => {
		expect(
			run([usage(50, {}), usage(95, {}), usage(86, {}), usage(84, {})]),
		).toEqual([
			[],
			[{ kind: "usage_high", name: "RAM", level: "warning", percent: 95 }],
			[],
			[{ kind: "usage_ok", name: "RAM", percent: 84 }],
		]);
	});

	test("a restart Docker made since the last reading is failing, even when up for minutes", () => {
		const up = (restartCount: number) =>
			container("ls", { restartCount, status: "Up 3 minutes (healthy)" });
		expect(
			run([
				reading([up(5)]),
				reading([up(6)]),
				reading([up(7)]),
				reading([up(7)]),
				reading([up(7)]),
			]),
		).toEqual([
			[],
			[{ kind: "container_failing", name: "ls", detail: "restarting" }],
			[],
			[],
			[{ kind: "container_recovered", name: "ls" }],
		]);
	});

	test("a manual restart, which Docker does not count, raises nothing", () => {
		expect(
			run([
				reading([container("api", { restartCount: 0 })]),
				reading([
					container("api", {
						restartCount: 0,
						status: "Up 10 seconds (healthy)",
					}),
				]),
			]),
		).toEqual([[], []]);
	});

	test("a reading without a count neither clears nor hides a crash loop", () => {
		const up = (restartCount: number | null) =>
			container("ls", { restartCount, status: "Up 3 minutes (healthy)" });
		expect(
			run([
				reading([up(5)]),
				reading([up(6)]),
				reading([up(null)]),
				reading([up(8)]),
				reading([up(8)]),
				reading([up(8)]),
			]),
		).toEqual([
			[],
			[{ kind: "container_failing", name: "ls", detail: "restarting" }],
			[],
			[],
			[],
			[{ kind: "container_recovered", name: "ls" }],
		]);
	});

	test("a container started again at two readings in a row is failing, whoever restarts it", () => {
		const started = (at: string) =>
			container("app", { restartCount: 0, startedAt: at });
		expect(
			run([
				reading([started("2026-11-22T10:00:00Z")]),
				reading([started("2026-11-22T10:04:00Z")]),
				reading([started("2026-11-22T10:09:00Z")]),
			]),
		).toEqual([
			[],
			[],
			[{ kind: "container_failing", name: "app", detail: "restarting" }],
		]);
	});

	test("an exited container whose count went up is stopped, not restarting", () => {
		expect(
			run([
				reading([container("job", { restartCount: 2 })]),
				reading([
					container("job", {
						restartCount: 3,
						state: "exited",
						health: null,
						exitCode: 1,
						status: "Exited (1) 1 minute ago",
					}),
				]),
			]),
		).toEqual([[], [{ kind: "container_stopped", name: "job", detail: "1" }]]);
	});
});
