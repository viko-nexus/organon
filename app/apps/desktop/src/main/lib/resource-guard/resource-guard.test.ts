import { describe, expect, test } from "bun:test";
import type {
	GuardAction,
	GuardProcess,
	PressureLevel,
} from "shared/resource-guard/policy";
import { createResourceGuard } from "./resource-guard";

const tsc: GuardProcess = {
	pid: 10,
	name: "tsc",
	memoryMb: 6_000,
	agent: true,
};

function setup(levels: PressureLevel[]) {
	let clock = 0;
	let enabled = true;
	const signals: string[] = [];
	const events: string[] = [];
	const notified: GuardAction["kind"][] = [];
	const alive = new Set([tsc.pid]);
	const guard = createResourceGuard({
		enabled: () => enabled,
		readLevel: async () => levels.shift() ?? "normal",
		readProcesses: async () => [tsc],
		signal: (pid, name) => {
			signals.push(`${name} ${pid}`);
			return alive.has(pid);
		},
		sleepMessages: () => events.push("sleep"),
		holdAutomations: () => events.push("hold"),
		releaseAutomations: () => events.push("release"),
		notify: (action) => notified.push(action.kind),
		onState: () => {},
		now: () => clock,
	});
	return {
		guard,
		signals,
		events,
		notified,
		alive,
		advance: (ms: number) => {
			clock += ms;
		},
		disable: () => {
			enabled = false;
		},
	};
}

async function steps(t: ReturnType<typeof setup>, count: number, ms = 10_000) {
	for (let i = 0; i < count; i++) {
		await t.guard.check();
		t.advance(ms);
	}
}

describe("createResourceGuard", () => {
	test("pauses on critical and resumes once memory is normal again", async () => {
		const t = setup([
			"critical",
			"critical",
			"critical",
			"normal",
			"normal",
			"normal",
			"normal",
		]);
		await steps(t, 7);
		expect(t.events).toEqual(["sleep", "hold", "release"]);
		expect(t.signals).toEqual(["SIGSTOP 10", "SIGCONT 10"]);
		expect(t.notified).toEqual(["pressure", "pause", "recovered"]);
		expect(t.guard.view().paused).toEqual([]);
	});

	test("the owner's Resume continues the process and keeps it from being paused again", async () => {
		const t = setup(Array(8).fill("critical"));
		await steps(t, 3);
		expect(t.guard.view().paused.map((process) => process.pid)).toEqual([10]);
		expect(t.guard.resume(10)).toBe(true);
		await steps(t, 5);
		expect(t.signals).toEqual(["SIGSTOP 10", "SIGCONT 10"]);
		expect(t.guard.view().paused).toEqual([]);
	});

	test("Stop ends the process: SIGTERM, then SIGCONT so it can act on it", async () => {
		const t = setup(Array(3).fill("critical"));
		await steps(t, 3);
		expect(t.guard.stop(10)).toBe(true);
		expect(t.signals.slice(1)).toEqual(["SIGTERM 10", "SIGCONT 10"]);
		expect(t.guard.view().paused).toEqual([]);
	});

	test("turning the guard off resumes what it paused and ends the hold", async () => {
		const t = setup(Array(3).fill("critical"));
		await steps(t, 3);
		t.disable();
		await t.guard.check();
		expect(t.signals).toEqual(["SIGSTOP 10", "SIGCONT 10"]);
		expect(t.events).toEqual(["sleep", "hold", "release"]);
	});

	test("a process that is gone is dropped instead of paused", async () => {
		const t = setup(Array(3).fill("critical"));
		t.alive.clear();
		await steps(t, 3);
		expect(t.guard.view().paused).toEqual([]);
		expect(t.notified).toEqual(["pressure"]);
	});
});
