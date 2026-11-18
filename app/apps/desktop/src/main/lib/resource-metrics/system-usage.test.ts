import { describe, expect, test } from "bun:test";
import type os from "node:os";
import { tmpdir } from "node:os";
import {
	cpuBusyBetween,
	createSystemUsageSampler,
	memoryUsedFromVmStat,
	sumCpuTimes,
} from "./system-usage";

const core = (busy: number, idle: number): os.CpuInfo => ({
	model: "test",
	speed: 0,
	times: { user: busy, nice: 0, sys: 0, idle, irq: 0 },
});

const VM_STAT = `Mach Virtual Memory Statistics: (page size of 16384 bytes)
Pages free:                                     4163.
Pages active:                                 184287.
Pages wired down:                             178603.
Pages purgeable:                                   4.
File-backed pages:                            127840.
Anonymous pages:                              239668.
Pages occupied by compressor:                 459180.
`;

describe("system usage", () => {
	test("CPU busy is the share of non-idle time between two samples", () => {
		const before = sumCpuTimes([core(100, 900), core(100, 900)]);
		const after = sumCpuTimes([core(150, 950), core(200, 900)]);
		expect(cpuBusyBetween(before, after)).toBe(0.75);
		expect(cpuBusyBetween(after, after)).toBe(0);
	});

	test("memory used counts app, wired and compressed pages, as Activity Monitor does", () => {
		expect(memoryUsedFromVmStat(VM_STAT)).toBe(
			(239668 - 4 + 178603 + 459180) * 16384,
		);
		expect(memoryUsedFromVmStat("not vm_stat")).toBeNull();
	});

	test("a sample reports all three as fractions of their totals", async () => {
		let busy = 0;
		const sample = createSystemUsageSampler({
			cpus: () => {
				busy += 50;
				return [core(busy, 100 + busy)];
			},
			storagePath: tmpdir(),
			now: () => 42,
			firstSampleGapMs: 0,
		});

		const usage = await sample();

		expect(usage.cpu).toBe(0.5);
		expect(usage.collectedAt).toBe(42);
		for (const amount of [usage.memory, usage.storage]) {
			expect(amount.totalBytes).toBeGreaterThan(0);
			expect(amount.usedBytes).toBeLessThanOrEqual(amount.totalBytes);
			expect(amount.fraction).toBeGreaterThan(0);
			expect(amount.fraction).toBeLessThanOrEqual(1);
		}
	});
});
