import type { ServerReading } from "shared/servers";
import { readingSummary } from "../readingSummary";

export function formatUptime(seconds: number): string {
	const days = Math.floor(seconds / 86_400);
	const hours = Math.floor((seconds % 86_400) / 3_600);
	return days > 0 ? `${days} d ${hours} h` : `${hours} h`;
}

/** One line of what Organon last read, for a prompt to an AI agent. */
export function readingFacts(reading: ServerReading): string {
	return [
		reading.os,
		readingSummary(reading),
		reading.load &&
			`load ${reading.load.map((n) => n.toFixed(2)).join(" ")} (1, 5, 15 min)${reading.cpuCount ? ` on ${reading.cpuCount} CPU` : ""}`,
		reading.uptimeSeconds !== null &&
			`up ${formatUptime(reading.uptimeSeconds)}`,
	]
		.filter(Boolean)
		.join(" · ");
}
