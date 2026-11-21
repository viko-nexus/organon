import type { ServerContainers, ServerReading } from "shared/servers";
import { readingSummary } from "../readingSummary";

export function formatUptime(seconds: number): string {
	const days = Math.floor(seconds / 86_400);
	const hours = Math.floor((seconds % 86_400) / 3_600);
	return days > 0 ? `${days} d ${hours} h` : `${hours} h`;
}

function containerFacts(containers: ServerContainers | null): string | null {
	if (!containers || containers.state === "absent") return null;
	if (containers.state === "denied")
		return "Docker not readable by this SSH user";
	if (containers.state === "unavailable") {
		return `Docker did not answer (${containers.message})`;
	}
	const { items } = containers;
	const running = items.filter((item) => item.state === "running").length;
	const exited = items.filter((item) => item.state === "exited").length;
	const failing = items
		.filter(
			(item) => item.health === "unhealthy" || item.state === "restarting",
		)
		.map((item) => item.name);
	return `${items.length} containers: ${running} running, ${exited} exited${failing.length ? `, failing: ${failing.join(", ")}` : ""}`;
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
		containerFacts(reading.containers),
	]
		.filter(Boolean)
		.join(" · ");
}
