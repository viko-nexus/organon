import { isContainerFailing, type ServerReadResult } from "./reading";

/** Failed readings in a row before a server counts as offline. */
export const OFFLINE_AFTER_FAILURES = 3;

export type UsageLevel = "ok" | "warning" | "critical";

/** Netdata's RAM and disk lines; a level clears only below its clear line. */
const WARNING_PERCENT = 90;
const CRITICAL_PERCENT = 98;
const RAM_CLEAR_PERCENT = 85;
const DISK_CLEAR_PERCENT = 80;
const RAM = "RAM";

const RANK: Record<UsageLevel, number> = { ok: 0, warning: 1, critical: 2 };

function usageLevel(
	before: UsageLevel | undefined,
	percent: number,
	clearPercent: number,
): UsageLevel {
	if (percent >= CRITICAL_PERCENT) return "critical";
	if (before && before !== "ok" && percent >= clearPercent) return "warning";
	return percent >= WARNING_PERCENT ? "warning" : "ok";
}

export type ServerAlert =
	| { kind: "offline"; detail: string }
	| {
			kind: "usage_high";
			/** "RAM", or a disk's mount point. */
			name: string;
			level: Exclude<UsageLevel, "ok">;
			percent: number;
	  }
	| { kind: "usage_ok"; name: string; percent: number }
	| { kind: "online" }
	| { kind: "container_failing"; name: string; detail: string }
	| { kind: "container_recovered"; name: string }
	| { kind: "container_stopped"; name: string; detail: string }
	| { kind: "web_down"; name: string; detail: string }
	| { kind: "web_up"; name: string };

/** Readings in a row without a failure before a container counts as recovered. */
export const CONTAINER_CLEAR_READINGS = 2;

interface ContainerSnapshot {
	running: boolean;
	failing: boolean;
	restartCount: number | null;
	startedAt: string | null;
	/** Readings in a row at which the container had started again. */
	startsInRow: number;
	/** Readings in a row without a failure while still counted as failing. */
	calm: number;
}

/** What the last readings left behind, to compare the next one with. */
export interface ServerSnapshot {
	failures: number;
	offline: boolean;
	/** Null until a reading has listed them. */
	containers: Map<string, ContainerSnapshot> | null;
	web: Map<string, string> | null;
	/** RAM and each mount; null until a reading has listed them. */
	usage: Map<string, UsageLevel> | null;
}

/**
 * Alerts for what changed since the last reading: nothing on the first one,
 * one alert per change, none while a state holds.
 */
export function serverAlerts(
	previous: ServerSnapshot | undefined,
	result: ServerReadResult,
): { snapshot: ServerSnapshot; alerts: ServerAlert[] } {
	const alerts: ServerAlert[] = [];
	if (result.status !== "ok") {
		const failures = (previous?.failures ?? 0) + 1;
		const offline = failures >= OFFLINE_AFTER_FAILURES;
		if (offline && !previous?.offline) {
			alerts.push({ kind: "offline", detail: result.message });
		}
		return {
			snapshot: {
				failures,
				offline,
				containers: previous?.containers ?? null,
				web: previous?.web ?? null,
				usage: previous?.usage ?? null,
			},
			alerts,
		};
	}
	if (previous?.offline) alerts.push({ kind: "online" });

	const { containers, webServices, memory, disks } = result.reading;

	const usageBefore = previous?.usage ?? null;
	const usage = new Map<string, UsageLevel>();
	const measured: Array<[string, number, number]> = [
		...(memory
			? [[RAM, memory.percent, RAM_CLEAR_PERCENT] as [string, number, number]]
			: []),
		...disks.map(
			(disk) =>
				[disk.mount, disk.percent, DISK_CLEAR_PERCENT] as [
					string,
					number,
					number,
				],
		),
	];
	for (const [name, percent, clearPercent] of measured) {
		const before = usageBefore?.get(name);
		const level = usageLevel(before, percent, clearPercent);
		usage.set(name, level);
		if (!before) continue;
		if (level !== "ok" && RANK[level] > RANK[before]) {
			alerts.push({ kind: "usage_high", name, level, percent });
		} else if (level === "ok" && before !== "ok") {
			alerts.push({ kind: "usage_ok", name, percent });
		}
	}
	let containerMap = previous?.containers ?? null;
	if (containers?.state === "ok") {
		const next = new Map<string, ContainerSnapshot>();
		for (const item of containers.items) {
			const before = containerMap?.get(item.name);
			const live = item.state === "running" || item.state === "restarting";
			const restartedSince =
				live &&
				item.restartCount !== null &&
				before?.restartCount != null &&
				item.restartCount > before.restartCount;
			const startedAgain =
				item.startedAt !== null &&
				before?.startedAt != null &&
				item.startedAt !== before.startedAt;
			const startsInRow = startedAgain ? (before?.startsInRow ?? 0) + 1 : 0;
			const failingNow =
				isContainerFailing(item) ||
				restartedSince ||
				(live && startsInRow >= 2);
			let failing = failingNow;
			let calm = 0;
			const running = item.state === "running";
			const countUnknown =
				item.restartCount === null && before?.restartCount != null;
			if (before) {
				if (failingNow && !before.failing) {
					alerts.push({
						kind: "container_failing",
						name: item.name,
						detail: item.health === "unhealthy" ? "unhealthy" : "restarting",
					});
				} else if (!failingNow && before.failing && countUnknown) {
					calm = before.calm;
					failing = true;
				} else if (!failingNow && before.failing) {
					calm = before.calm + 1;
					if (calm >= CONTAINER_CLEAR_READINGS) {
						alerts.push({ kind: "container_recovered", name: item.name });
						calm = 0;
					} else {
						failing = true;
					}
				}
				if (
					before.running &&
					(item.state === "exited" || item.state === "dead")
				) {
					alerts.push({
						kind: "container_stopped",
						name: item.name,
						detail: item.exitCode === null ? item.state : String(item.exitCode),
					});
				}
			}
			next.set(item.name, {
				running,
				failing,
				calm,
				restartCount: item.restartCount ?? before?.restartCount ?? null,
				startedAt: item.startedAt ?? before?.startedAt ?? null,
				startsInRow,
			});
		}
		containerMap = next;
	}

	let webMap = previous?.web ?? null;
	if (webServices) {
		const next = new Map<string, string>();
		for (const unit of webServices) {
			const before = webMap?.get(unit.name);
			if (before === "active" && unit.state !== "active") {
				alerts.push({ kind: "web_down", name: unit.name, detail: unit.state });
			} else if (
				before !== undefined &&
				before !== "active" &&
				unit.state === "active"
			) {
				alerts.push({ kind: "web_up", name: unit.name });
			}
			next.set(unit.name, unit.state);
		}
		webMap = next;
	}

	return {
		snapshot: {
			failures: 0,
			offline: false,
			containers: containerMap,
			web: webMap,
			usage,
		},
		alerts,
	};
}
