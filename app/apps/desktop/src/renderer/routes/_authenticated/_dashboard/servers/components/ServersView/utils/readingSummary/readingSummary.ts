import type { ServerReading } from "shared/servers";

/** One line for a tooltip: CPU, RAM and the fullest disk. */
export function readingSummary(reading: ServerReading): string {
	const fullest = reading.disks.reduce<ServerReading["disks"][number] | null>(
		(top, disk) => (!top || disk.percent > top.percent ? disk : top),
		null,
	);
	return [
		reading.cpuPercent !== null && `CPU ${reading.cpuPercent}%`,
		reading.memory && `RAM ${reading.memory.percent}%`,
		fullest && `${fullest.mount} ${fullest.percent}%`,
	]
		.filter(Boolean)
		.join(" · ");
}
