import type { GuardProcess } from "shared/resource-guard/policy";
import {
	getSubtreePids,
	type ProcessSnapshot,
} from "../resource-metrics/process-tree";

const BYTES_PER_MB = 1024 * 1024;

export interface GuardRoots {
	desktopPid: number;
	hostServicePids: number[];
	ptyDaemonPids: number[];
}

/**
 * The heaviest processes for the guard. What runs below a host service's
 * or terminal daemon's direct children (a chat agent's tool, a command in a
 * terminal) is an agent process; Organon's own processes are left out.
 */
export function classifyProcesses(
	snapshot: ProcessSnapshot,
	roots: GuardRoots,
	limit = 8,
): GuardProcess[] {
	const own = new Set(getSubtreePids(snapshot, roots.desktopPid));
	const agent = new Set<number>();
	for (const root of [...roots.hostServicePids, ...roots.ptyDaemonPids]) {
		own.add(root);
		for (const child of snapshot.childrenOf.get(root) ?? []) {
			own.add(child);
			for (const pid of getSubtreePids(snapshot, child)) {
				if (pid !== child) agent.add(pid);
			}
		}
	}
	return [...snapshot.byPid.values()]
		.filter((info) => !own.has(info.pid))
		.sort((a, b) => b.memory - a.memory)
		.slice(0, limit)
		.map((info) => ({
			pid: info.pid,
			name: info.name ?? String(info.pid),
			memoryMb: Math.round(info.memory / BYTES_PER_MB),
			agent: agent.has(info.pid),
		}));
}
