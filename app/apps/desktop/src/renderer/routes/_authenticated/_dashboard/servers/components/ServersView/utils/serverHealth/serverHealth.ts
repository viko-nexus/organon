import type { ServerReadResult } from "shared/servers";

export type ServerHealth =
	| "ok"
	| "warning"
	| "critical"
	| "attention"
	| "unknown";

/** Warning and critical lines follow Netdata's defaults for RAM and disk. */
const WARNING_PERCENT = 90;
const CRITICAL_PERCENT = 98;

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
	if (highest >= CRITICAL_PERCENT) return "critical";
	if (highest >= WARNING_PERCENT) return "warning";
	if (result.reading.webServices?.some((unit) => unit.state === "failed")) {
		return "warning";
	}
	// An exited container can be a finished job; only a failing one warns.
	const containers = result.reading.containers;
	if (
		containers?.state === "ok" &&
		containers.items.some(
			(item) => item.health === "unhealthy" || item.state === "restarting",
		)
	) {
		return "warning";
	}
	return "ok";
}
