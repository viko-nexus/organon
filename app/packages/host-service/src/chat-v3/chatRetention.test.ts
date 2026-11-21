import { describe, expect, it } from "bun:test";
import { scheduleChatRetention } from "./chatRetention";

describe("scheduleChatRetention", () => {
	it("purges once after the first delay, then on every interval, until stopped", async () => {
		let runs = 0;
		const stop = scheduleChatRetention(
			() => {
				runs++;
				return 0;
			},
			{ firstDelayMs: 5, everyMs: 10 },
		);
		await Bun.sleep(30);
		const seen = runs;
		stop();
		await Bun.sleep(25);
		expect(seen).toBeGreaterThanOrEqual(2);
		expect(runs).toBe(seen);
	});

	it("keeps going when a purge throws", async () => {
		let runs = 0;
		const stop = scheduleChatRetention(
			() => {
				runs++;
				throw new Error("chat.db busy");
			},
			{ firstDelayMs: 1, everyMs: 5 },
		);
		await Bun.sleep(20);
		stop();
		expect(runs).toBeGreaterThanOrEqual(2);
	});
});
