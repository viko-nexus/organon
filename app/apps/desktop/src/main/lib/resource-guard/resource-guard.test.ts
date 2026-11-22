import { describe, expect, test } from "bun:test";
import type {
	GuardAction,
	GuardProcess,
	PressureLevel,
} from "shared/resource-guard/policy";
import { createResourceGuard, type PausedRecord } from "./resource-guard";

const tsc: GuardProcess = {
	pid: 10,
	name: "tsc",
	memoryMb: 6_000,
	agent: true,
};

function setup(levels: PressureLevel[], saved: PausedRecord[] = []) {
	let clock = 0;
	let enabled = true;
	const signals: string[] = [];
	const events: string[] = [];
	const notified: GuardAction["kind"][] = [];
	const running = new Map<number, string>([[tsc.pid, "start-1 tsc"]]);
	let disk = saved;
	const guard = createResourceGuard({
		enabled: () => enabled,
		readLevel: async () => levels.shift() ?? "normal",
		readProcesses: async () => (running.has(tsc.pid) ? [tsc] : []),
		identify: async (pid) => running.get(pid) ?? null,
		signal: (pid, name) => {
			signals.push(`${name} ${pid}`);
		},
		loadPaused: () => disk,
		savePaused: (records) => {
			disk = records;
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
		running,
		disk: () => disk,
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
	test("pauses on critical, keeps a record, and resumes once memory is normal", async () => {
		const t = setup(["critical", "critical", "critical"]);
		await steps(t, 3);
		expect(t.signals).toEqual(["SIGSTOP 10"]);
		expect(t.disk()).toEqual([{ pid: 10, identity: "start-1 tsc" }]);
		await steps(t, 4);
		expect(t.events).toEqual(["sleep", "hold", "release"]);
		expect(t.signals).toEqual(["SIGSTOP 10", "SIGCONT 10"]);
		expect(t.notified).toEqual(["pressure", "pause", "recovered"]);
		expect(t.disk()).toEqual([]);
	});

	test("never signals a pid that now belongs to another process", async () => {
		const t = setup(["critical", "critical", "critical"]);
		await steps(t, 3);
		t.running.set(tsc.pid, "start-2 other");
		expect(await t.guard.stopProcess(10)).toBe(false);
		await steps(t, 4);
		expect(t.signals).toEqual(["SIGSTOP 10"]);
		expect(t.guard.view().paused).toEqual([]);
	});

	test("the owner's Resume continues the process and keeps it from being paused again", async () => {
		const t = setup(Array(8).fill("critical"));
		await steps(t, 3);
		expect(await t.guard.resumeProcess(10)).toBe(true);
		await steps(t, 5);
		expect(t.signals).toEqual(["SIGSTOP 10", "SIGCONT 10"]);
		expect(t.guard.view().paused).toEqual([]);
	});

	test("Stop ends the process: SIGTERM, then SIGCONT so it can act on it", async () => {
		const t = setup(Array(3).fill("critical"));
		await steps(t, 3);
		expect(await t.guard.stopProcess(10)).toBe(true);
		expect(t.signals.slice(1)).toEqual(["SIGTERM 10", "SIGCONT 10"]);
		expect(t.guard.view().paused).toEqual([]);
	});

	test("turning the guard off, or stopping it, resumes what it paused", async () => {
		const t = setup(Array(3).fill("critical"));
		await steps(t, 3);
		t.disable();
		await t.guard.check();
		expect(t.signals).toEqual(["SIGSTOP 10", "SIGCONT 10"]);
		expect(t.events).toEqual(["sleep", "hold", "release"]);

		const u = setup(Array(3).fill("critical"));
		await steps(u, 3);
		await u.guard.stop();
		expect(u.signals).toEqual(["SIGSTOP 10", "SIGCONT 10"]);
		await u.guard.check();
		expect(u.signals).toHaveLength(2);
	});

	test("on launch, resumes what an earlier run left paused, if it is the same process", async () => {
		const t = setup(
			[],
			[
				{ pid: 10, identity: "start-1 tsc" },
				{ pid: 11, identity: "gone" },
			],
		);
		await t.guard.recover();
		expect(t.signals).toEqual(["SIGCONT 10"]);
		expect(t.disk()).toEqual([]);
	});
});
