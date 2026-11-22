import { describe, expect, test } from "bun:test";
import type {
	ProcessInfo,
	ProcessSnapshot,
} from "../resource-metrics/process-tree";
import { classifyProcesses } from "./guard-processes";

const MB = 1024 * 1024;

function snapshot(processes: Array<[number, number, string, number]>) {
	const byPid = new Map<number, ProcessInfo>();
	const childrenOf = new Map<number, number[]>();
	for (const [pid, ppid, name, memoryMb] of processes) {
		byPid.set(pid, { pid, ppid, cpu: 0, memory: memoryMb * MB, name });
		childrenOf.set(ppid, [...(childrenOf.get(ppid) ?? []), pid]);
	}
	return { byPid, childrenOf } satisfies ProcessSnapshot;
}

describe("classifyProcesses", () => {
	test("marks what agents run under Organon, skips Organon itself, heaviest first", () => {
		const result = classifyProcesses(
			snapshot([
				[1, 0, "launchd", 10],
				[100, 1, "Organon", 500],
				[101, 100, "Organon Helper (Renderer)", 900],
				[200, 1, "Organon", 300],
				[201, 200, "claude", 400],
				[202, 201, "tsc", 6_000],
				[300, 1, "Organon", 30],
				[301, 300, "zsh", 5],
				[302, 301, "node", 1_500],
				[400, 1, "Code Helper (Plugin)", 2_000],
				[401, 400, "tsc", 7_000],
			]),
			{ desktopPid: 100, hostServicePids: [200], ptyDaemonPids: [300] },
		);
		expect(result).toEqual([
			{ pid: 401, name: "tsc", memoryMb: 7_000, agent: false },
			{ pid: 202, name: "tsc", memoryMb: 6_000, agent: true },
			{ pid: 400, name: "Code Helper (Plugin)", memoryMb: 2_000, agent: false },
			{ pid: 302, name: "node", memoryMb: 1_500, agent: true },
			{ pid: 1, name: "launchd", memoryMb: 10, agent: false },
		]);
	});
});
