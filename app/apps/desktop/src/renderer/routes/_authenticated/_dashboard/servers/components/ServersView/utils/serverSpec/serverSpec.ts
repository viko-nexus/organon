import type { ServerReading } from "shared/servers";

function formatSize(kb: number): string {
	const gb = kb / 1024 / 1024;
	const [value, unit] = gb >= 1024 ? [gb / 1024, "TB"] : [gb, "GB"];
	const shown = value >= 10 ? Math.round(value) : Math.round(value * 10) / 10;
	return `${shown} ${unit}`;
}

/** The server's size: CPU count, total RAM and the sum of its disks. */
export function serverSpec(reading: ServerReading): string {
	const storageKb = reading.disks.reduce((sum, disk) => sum + disk.sizeKb, 0);
	return [
		reading.cpuCount && `${reading.cpuCount} CPU`,
		reading.memory && `${formatSize(reading.memory.totalKb)} RAM`,
		storageKb > 0 && `${formatSize(storageKb)} disk`,
	]
		.filter(Boolean)
		.join(" · ");
}
