import type { GuardProcess } from "shared/resource-guard/policy";
import {
	getSubtreePids,
	type ProcessSnapshot,
} from "../resource-metrics/process-tree";

const BYTES_PER_MB = 1024 * 1024;

/**
 * A host service runs chat agents through an adapter (host → adapter →
 * agent → tool), and a terminal daemon runs shells (daemon → shell →
 * command → child). Only depth 3 and below is a tool or a command's child;
 * pausing a shell's own job would hand the terminal back to the shell.
 */
const AGENT_DEPTH = 3;

export interface GuardRoots {
	desktopPid: number;
	hostServicePids: number[];
	ptyDaemonPids: number[];
}

/** Each pid below a host service or terminal daemon, with its depth. */
function depthsBelowRoots(
	snapshot: ProcessSnapshot,
	roots: GuardRoots,
): Map<number, number> {
	const depths = new Map<number, number>();
	const ownName = snapshot.byPid.get(roots.desktopPid)?.name;
	for (const root of [...roots.hostServicePids, ...roots.ptyDaemonPids]) {
		// Host services and terminal daemons run Organon's own executable.
		if (!ownName || snapshot.byPid.get(root)?.name !== ownName) continue;
		const queue: Array<[number, number]> = [[root, 0]];
		while (queue.length > 0) {
			const [pid, depth] = queue.shift() as [number, number];
			const known = depths.get(pid);
			if (known !== undefined && known <= depth) continue;
			depths.set(pid, depth);
			for (const child of snapshot.childrenOf.get(pid) ?? []) {
				queue.push([child, depth + 1]);
			}
		}
	}
	return depths;
}

/** Processes the guard may pause. */
export function agentPids(
	snapshot: ProcessSnapshot,
	roots: GuardRoots,
): number[] {
	return [...depthsBelowRoots(snapshot, roots)]
		.filter(([, depth]) => depth >= AGENT_DEPTH)
		.map(([pid]) => pid);
}

/**
 * Every agent process and the heaviest other processes, heaviest first.
 * Organon's own processes, and the agents and shells it runs, are left out.
 */
export function classifyProcesses(
	snapshot: ProcessSnapshot,
	roots: GuardRoots,
	otherLimit = 8,
): GuardProcess[] {
	const depths = depthsBelowRoots(snapshot, roots);
	const desktop = new Set(getSubtreePids(snapshot, roots.desktopPid));
	const toProcess = (pid: number, agent: boolean): GuardProcess => {
		const info = snapshot.byPid.get(pid);
		return {
			pid,
			name: info?.name ?? String(pid),
			memoryMb: Math.round((info?.memory ?? 0) / BYTES_PER_MB),
			agent,
		};
	};
	const agents = [...depths]
		.filter(([pid, depth]) => depth >= AGENT_DEPTH && snapshot.byPid.has(pid))
		.map(([pid]) => toProcess(pid, true));
	const others = [...snapshot.byPid.values()]
		.filter((info) => !depths.has(info.pid) && !desktop.has(info.pid))
		.sort((a, b) => b.memory - a.memory)
		.slice(0, otherLimit)
		.map((info) => toProcess(info.pid, false));
	return [...agents, ...others].sort((a, b) => b.memoryMb - a.memoryMb);
}
