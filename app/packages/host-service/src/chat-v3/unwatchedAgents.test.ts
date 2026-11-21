import { describe, expect, test } from "bun:test";
import { scheduleUnwatchedAgentStop } from "./unwatchedAgents";

const wait = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

describe("scheduleUnwatchedAgentStop", () => {
	test("sweeps on every interval until it is stopped", async () => {
		let sweeps = 0;
		const stop = scheduleUnwatchedAgentStop(
			async () => {
				sweeps += 1;
				return [];
			},
			{ everyMs: 10 },
		);
		await wait(45);
		stop();
		const after = sweeps;
		expect(after).toBeGreaterThanOrEqual(2);
		await wait(30);
		expect(sweeps).toBe(after);
	});

	test("a failed sweep does not end the schedule", async () => {
		let sweeps = 0;
		const stop = scheduleUnwatchedAgentStop(
			async () => {
				sweeps += 1;
				throw new Error("boom");
			},
			{ everyMs: 10 },
		);
		await wait(45);
		stop();
		expect(sweeps).toBeGreaterThanOrEqual(2);
	});
});
