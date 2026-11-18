import { execFile } from "node:child_process";
import { statfs } from "node:fs/promises";
import os from "node:os";
import { promisify } from "node:util";

const execFileAsync = promisify(execFile);

export interface CpuTimes {
	idle: number;
	total: number;
}

export interface UsageAmount {
	usedBytes: number;
	totalBytes: number;
	/** 0 to 1. */
	fraction: number;
}

export interface SystemUsage {
	/** Share of all cores busy since the last sample, 0 to 1. */
	cpu: number;
	memory: UsageAmount;
	storage: UsageAmount;
	collectedAt: number;
}

const ratio = (used: number, total: number): number =>
	total > 0 ? Math.min(1, Math.max(0, used / total)) : 0;

export function sumCpuTimes(cpus: os.CpuInfo[]): CpuTimes {
	let idle = 0;
	let total = 0;
	for (const { times } of cpus) {
		idle += times.idle;
		total += times.user + times.nice + times.sys + times.idle + times.irq;
	}
	return { idle, total };
}

export function cpuBusyBetween(previous: CpuTimes, next: CpuTimes): number {
	const total = next.total - previous.total;
	if (total <= 0) return 0;
	return ratio(total - (next.idle - previous.idle), total);
}

/**
 * Memory in use the way Activity Monitor counts it: app memory (anonymous
 * pages that are not purgeable), wired memory and the compressor.
 */
export function memoryUsedFromVmStat(output: string): number | null {
	const pageSize = /page size of (\d+) bytes/.exec(output)?.[1];
	const pages = (label: string): number | null => {
		const match = new RegExp(`^${label}:\\s+(\\d+)\\.`, "m").exec(output);
		return match?.[1] ? Number(match[1]) : null;
	};
	const anonymous = pages("Anonymous pages");
	const purgeable = pages("Pages purgeable");
	const wired = pages("Pages wired down");
	const compressor = pages("Pages occupied by compressor");
	if (
		!pageSize ||
		anonymous === null ||
		purgeable === null ||
		wired === null ||
		compressor === null
	) {
		return null;
	}
	return (anonymous - purgeable + wired + compressor) * Number(pageSize);
}

/** Memory in use on this machine; on macOS as Activity Monitor counts it. */
export async function readMemoryUsage(): Promise<UsageAmount> {
	const totalBytes = os.totalmem();
	let usedBytes = totalBytes - os.freemem();
	if (process.platform === "darwin") {
		// os.freemem() on macOS counts only free pages, so cached files read as used.
		const { stdout } = await execFileAsync("/usr/bin/vm_stat").catch(() => ({
			stdout: "",
		}));
		usedBytes = memoryUsedFromVmStat(stdout) ?? usedBytes;
	}
	return { usedBytes, totalBytes, fraction: ratio(usedBytes, totalBytes) };
}

async function storageUsage(path: string): Promise<UsageAmount> {
	const stats = await statfs(path);
	const totalBytes = stats.blocks * stats.bsize;
	const usedBytes = totalBytes - stats.bavail * stats.bsize;
	return { usedBytes, totalBytes, fraction: ratio(usedBytes, totalBytes) };
}

/** CPU, memory and storage of this Mac, for the sidebar footer. */
export function createSystemUsageSampler({
	cpus = os.cpus,
	storagePath = os.homedir(),
	now = Date.now,
	firstSampleGapMs = 250,
}: {
	cpus?: () => os.CpuInfo[];
	storagePath?: string;
	now?: () => number;
	/** CPU busy is a difference, so the first call takes two samples this far apart. */
	firstSampleGapMs?: number;
} = {}) {
	let previous: CpuTimes | null = null;

	const cpuBusy = async (): Promise<number> => {
		if (!previous) {
			previous = sumCpuTimes(cpus());
			await new Promise((resolve) => setTimeout(resolve, firstSampleGapMs));
		}
		const next = sumCpuTimes(cpus());
		const busy = cpuBusyBetween(previous, next);
		previous = next;
		return busy;
	};

	return async (): Promise<SystemUsage> => {
		const [cpu, memory, storage] = await Promise.all([
			cpuBusy(),
			readMemoryUsage(),
			storageUsage(storagePath),
		]);
		return { cpu, memory, storage, collectedAt: now() };
	};
}
