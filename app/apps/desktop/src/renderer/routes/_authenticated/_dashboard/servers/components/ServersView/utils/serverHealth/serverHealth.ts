import { isContainerFailing, type ServerReadResult } from "shared/servers";

export type ServerHealth =
	| "ok"
	| "warning"
	| "critical"
	| "attention"
	| "unknown";

/** Warning and critical lines follow Netdata's defaults for RAM and disk. */
const WARNING_PERCENT = 90;
const CRITICAL_PERCENT = 98;
/**
 * 15-minute load per core (D-74). The owner's lines, not a vendor default:
 * past 2 the run queue waits, past 4 the server is stuck behind its work.
 */
const WARNING_LOAD_PER_CORE = 2;
const CRITICAL_LOAD_PER_CORE = 4;

export function serverHealth(
	result: ServerReadResult | undefined,
): ServerHealth {
	if (!result) return "unknown";
	if (result.status === "needs_key" || result.status === "host_key_unknown") {
		return "attention";
	}
	if (result.status !== "ok") return "critical";
	const { memory, disks } = result.reading;
	const highest = Math.max(
		memory?.percent ?? 0,
		...disks.map((disk) => disk.percent),
	);
	const { load, cpuCount } = result.reading;
	const loadPerCore = load && cpuCount ? load[2] / cpuCount : 0;
	if (highest >= CRITICAL_PERCENT || loadPerCore > CRITICAL_LOAD_PER_CORE) {
		return "critical";
	}
	if (highest >= WARNING_PERCENT || loadPerCore > WARNING_LOAD_PER_CORE) {
		return "warning";
	}
	if (result.reading.webServices?.some((unit) => unit.state === "failed")) {
		return "warning";
	}
	// An exited container can be a finished job; only a failing one warns.
	const containers = result.reading.containers;
	if (containers?.state === "ok" && containers.items.some(isContainerFailing)) {
		return "warning";
	}
	return "ok";
}
