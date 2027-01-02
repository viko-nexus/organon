import { describe, expect, test } from "bun:test";
import {
	type GuardProcess,
	type GuardReading,
	type GuardState,
	guardStep,
	spareProcess,
} from "./policy";

const SECOND = 1_000;
const tsc: GuardProcess = {
	pid: 10,
	name: "tsc",
	memoryMb: 6_000,
	agent: true,
};
const vite: GuardProcess = {
	pid: 11,
	name: "node",
	memoryMb: 1_500,
	agent: true,
};
const small: GuardProcess = { pid: 12, name: "rg", memoryMb: 300, agent: true };
const vscodeTsc: GuardProcess = {
	pid: 20,
	name: "tsc",
	memoryMb: 7_000,
	agent: false,
};

function run(readings: GuardReading[], start?: GuardState) {
	let state = start;
	const all: ReturnType<typeof guardStep>["actions"][] = [];
	for (const reading of readings) {
		const next = guardStep(state, reading);
		state = next.state;
		all.push(next.actions);
	}
	return { state: state as GuardState, actions: all };
}

const at = (
	seconds: number,
	level: GuardReading["level"],
	processes = [tsc],
) => ({
	at: seconds * SECOND,
	level,
	processes,
});

describe("guardStep", () => {
	test("does nothing while memory is normal", () => {
		expect(run([at(0, "normal"), at(5, "normal")]).actions).toEqual([[], []]);
	});

	test("on warn: sleeps Messages and names the heaviest process once, automations keep running", () => {
		const { actions, state } = run([
			at(0, "normal"),
			at(5, "warn", [vite, vscodeTsc]),
			at(10, "warn", [vite, vscodeTsc]),
		]);
		expect(actions[1]).toEqual([
			{ kind: "sleep_messages" },
			{ kind: "pressure", level: "warn", heaviest: vscodeTsc },
		]);
		expect(actions[2]).toEqual([]);
		expect(state.holding).toBe(false);
	});

	test("holds automations and says so once more when warn turns critical", () => {
		const { actions, state } = run([at(0, "warn"), at(5, "critical")]);
		expect(actions[1]).toEqual([
			{ kind: "hold_automations" },
			{ kind: "pressure", level: "critical", heaviest: tsc },
		]);
		expect(state.holding).toBe(true);
	});

	test("after 30 s back on warn, ends the hold but keeps what it paused", () => {
		const { actions, state } = run([
			at(0, "critical"),
			at(20, "critical"),
			at(25, "warn"),
			at(50, "warn"),
			at(55, "warn"),
			at(60, "warn"),
			at(65, "critical"),
		]);
		expect(actions[0]).toEqual([
			{ kind: "sleep_messages" },
			{ kind: "hold_automations" },
			{ kind: "pressure", level: "critical", heaviest: tsc },
		]);
		expect(actions[1]).toEqual([{ kind: "pause", process: tsc }]);
		expect(actions[2]).toEqual([]);
		expect(actions[3]).toEqual([]);
		expect(actions[4]).toEqual([{ kind: "release_automations" }]);
		expect(actions[5]).toEqual([]);
		expect(actions[6]).toEqual([{ kind: "hold_automations" }]);
		expect(state.paused.map((process) => process.pid)).toEqual([10]);
	});

	test("after 20 s critical, pauses the heaviest agent process of 1 GB or more, 30 s apart", () => {
		const processes = [vscodeTsc, tsc, vite, small];
		const { actions, state } = run([
			at(0, "critical", processes),
			at(15, "critical", processes),
			at(20, "critical", processes),
			at(40, "critical", processes),
			at(50, "critical", processes),
			at(80, "critical", processes),
		]);
		expect(actions[1]).toEqual([]);
		expect(actions[2]).toEqual([{ kind: "pause", process: tsc }]);
		expect(actions[3]).toEqual([]);
		expect(actions[4]).toEqual([{ kind: "pause", process: vite }]);
		expect(actions[5]).toEqual([]);
		expect(state.paused.map((process) => process.pid)).toEqual([10, 11]);
	});

	test("never pauses a process outside Organon", () => {
		const { actions } = run([
			at(0, "critical", [vscodeTsc]),
			at(30, "critical", [vscodeTsc]),
		]);
		expect(actions[1]).toEqual([]);
	});

	test("after 30 s of normal, resumes what it paused and ends the hold", () => {
		const { actions, state } = run([
			at(0, "critical"),
			at(20, "critical"),
			at(25, "normal", []),
			at(50, "normal", []),
			at(55, "normal", []),
			at(60, "normal", []),
		]);
		expect(actions[1]).toEqual([{ kind: "pause", process: tsc }]);
		expect(actions[2]).toEqual([]);
		expect(actions[3]).toEqual([]);
		expect(actions[4]).toEqual([
			{ kind: "resume", pids: [10] },
			{ kind: "release_automations" },
			{ kind: "recovered", resumed: 1 },
		]);
		expect(actions[5]).toEqual([]);
		expect(state.paused).toEqual([]);
		expect(state.holding).toBe(false);
	});

	test("a process the owner resumed is not paused again for 10 minutes", () => {
		const first = run([at(0, "critical"), at(20, "critical")]);
		const spared = spareProcess(first.state, tsc.pid, 25 * SECOND);
		expect(spared.paused).toEqual([]);
		const later = run(
			[at(60, "critical"), at(624, "critical"), at(626, "critical")],
			spared,
		);
		expect(later.actions[0]).toEqual([]);
		expect(later.actions[1]).toEqual([]);
		expect(later.actions[2]).toEqual([{ kind: "pause", process: tsc }]);
	});

	test("notifies once per episode, even when the level flaps", () => {
		const { actions } = run([
			at(0, "warn"),
			at(10, "normal"),
			at(15, "warn"),
			at(20, "critical"),
			at(25, "warn"),
			at(30, "critical"),
			at(35, "normal"),
			at(70, "normal"),
			at(75, "warn"),
		]);
		const notices = actions.map((step) =>
			step.flatMap((action) =>
				action.kind === "pressure" ? [action.level] : [],
			),
		);
		expect(notices).toEqual([
			["warn"],
			[],
			[],
			["critical"],
			[],
			[],
			[],
			[],
			["warn"],
		]);
		expect(actions[2]).toEqual([{ kind: "sleep_messages" }]);
	});
});
