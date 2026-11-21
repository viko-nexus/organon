import type { ServerReadResult } from "./reading";

/** Failed readings in a row before a server counts as offline. */
export const OFFLINE_AFTER_FAILURES = 3;

export type ServerAlert =
	| { kind: "offline"; detail: string }
	| { kind: "online" }
	| { kind: "container_failing"; name: string; detail: string }
	| { kind: "container_recovered"; name: string }
	| { kind: "container_stopped"; name: string; detail: string }
	| { kind: "web_down"; name: string; detail: string }
	| { kind: "web_up"; name: string };

/** What the last readings left behind, to compare the next one with. */
export interface ServerSnapshot {
	failures: number;
	offline: boolean;
	/** Null until a reading has listed them. */
	containers: Map<string, { running: boolean; failing: boolean }> | null;
	web: Map<string, string> | null;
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
			},
			alerts,
		};
	}
	if (previous?.offline) alerts.push({ kind: "online" });

	const { containers, webServices } = result.reading;
	let containerMap = previous?.containers ?? null;
	if (containers?.state === "ok") {
		const next = new Map<string, { running: boolean; failing: boolean }>();
		for (const item of containers.items) {
			const failing =
				item.health === "unhealthy" || item.state === "restarting";
			const running = item.state === "running";
			const before = containerMap?.get(item.name);
			if (before) {
				if (failing && !before.failing) {
					alerts.push({
						kind: "container_failing",
						name: item.name,
						detail: item.state === "restarting" ? "restarting" : "unhealthy",
					});
				} else if (!failing && before.failing) {
					alerts.push({ kind: "container_recovered", name: item.name });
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
			next.set(item.name, { running, failing });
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
		},
		alerts,
	};
}
