import { describe, expect, test } from "bun:test";
import type {
	ProcessInfo,
	ProcessSnapshot,
} from "../resource-metrics/process-tree";
import { agentPids, classifyProcesses } from "./guard-processes";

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

// The shapes seen on this Mac: the host service is a child of the desktop,
// a daemon it has not adopted is its child, an adopted one is detached.
const tree = snapshot([
	[1, 0, "launchd", 10],
	[100, 1, "Organon", 500],
	[101, 100, "Organon Helper (Renderer)", 900],
	[200, 100, "Organon", 300],
	[201, 200, "claude-agent-acp", 100],
	[202, 201, "claude", 400],
	[203, 202, "bash", 5],
	[204, 203, "tsc", 6_000],
	[210, 200, "Organon", 30],
	[211, 210, "zsh", 5],
	[212, 211, "bun", 1_800],
	[213, 212, "tsc", 1_500],
	[300, 1, "Organon", 30],
	[301, 300, "zsh", 5],
	[302, 301, "claude", 400],
	[303, 302, "node", 1_200],
	[400, 1, "Code Helper (Plugin)", 2_000],
	[401, 400, "tsc", 7_000],
]);
const roots = {
	desktopPid: 100,
	hostServicePids: [200],
	ptyDaemonPids: [210, 300],
};

describe("agentPids", () => {
	test("is what runs below a chat agent or a terminal command", () => {
		expect(agentPids(tree, roots).sort((a, b) => a - b)).toEqual([
			203, 204, 213, 303,
		]);
	});
});

describe("classifyProcesses", () => {
	test("marks agent processes, keeps the heaviest others, leaves Organon out", () => {
		expect(classifyProcesses(tree, roots, 2)).toEqual([
			{ pid: 401, name: "tsc", memoryMb: 7_000, agent: false },
			{ pid: 204, name: "tsc", memoryMb: 6_000, agent: true },
			{ pid: 400, name: "Code Helper (Plugin)", memoryMb: 2_000, agent: false },
			{ pid: 213, name: "tsc", memoryMb: 1_500, agent: true },
			{ pid: 303, name: "node", memoryMb: 1_200, agent: true },
			{ pid: 203, name: "bash", memoryMb: 5, agent: true },
		]);
	});

	test("ignores a root pid that a stale manifest now points at another app", () => {
		const reused = snapshot([
			[100, 1, "Organon", 500],
			[500, 1, "Code", 300],
			[501, 500, "Code Helper", 100],
			[502, 501, "zsh", 5],
			[503, 502, "tsc", 7_000],
		]);
		expect(
			agentPids(reused, {
				desktopPid: 100,
				hostServicePids: [500],
				ptyDaemonPids: [],
			}),
		).toEqual([]);
	});
});
