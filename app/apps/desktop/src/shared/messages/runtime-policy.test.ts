import { describe, expect, test } from "bun:test";
import { decideMessagesRuntime, type RuntimeInput } from "./runtime-policy";

const MINUTE = 60_000;
const base: RuntimeInput = {
	enabled: true,
	mode: "saver",
	loaded: false,
	shown: false,
	now: 100 * MINUTE,
	activeSince: null,
	sleptAt: null,
	sleepAfterMs: 5 * MINUTE,
	wakeEveryMs: 15 * MINUTE,
};

describe("decideMessagesRuntime", () => {
	test("unloads a disabled service and never loads it", () => {
		expect(
			decideMessagesRuntime({ ...base, enabled: false, loaded: true }),
		).toBe("sleep");
		expect(
			decideMessagesRuntime({ ...base, enabled: false, shown: true }),
		).toBe(null);
	});

	test("loads a service that is shown, in every mode", () => {
		for (const mode of ["saver", "always", "manual"] as const) {
			expect(decideMessagesRuntime({ ...base, mode, shown: true })).toBe(
				"load",
			);
		}
	});

	test("never puts a shown service to sleep", () => {
		expect(
			decideMessagesRuntime({
				...base,
				loaded: true,
				shown: true,
				activeSince: 0,
			}),
		).toBe(null);
	});

	test("always mode loads at start and stays loaded", () => {
		expect(decideMessagesRuntime({ ...base, mode: "always" })).toBe("load");
		expect(
			decideMessagesRuntime({
				...base,
				mode: "always",
				loaded: true,
				activeSince: 0,
			}),
		).toBe(null);
	});

	test("manual mode never loads or sleeps on its own", () => {
		expect(decideMessagesRuntime({ ...base, mode: "manual" })).toBe(null);
		expect(
			decideMessagesRuntime({
				...base,
				mode: "manual",
				loaded: true,
				activeSince: 0,
			}),
		).toBe(null);
	});

	test("saver mode loads at start, then sleeps after the idle time", () => {
		expect(decideMessagesRuntime(base)).toBe("load");
		const loaded = {
			...base,
			loaded: true,
			activeSince: base.now - 4 * MINUTE,
		};
		expect(decideMessagesRuntime(loaded)).toBe(null);
		expect(
			decideMessagesRuntime({ ...loaded, activeSince: base.now - 5 * MINUTE }),
		).toBe("sleep");
	});

	test("saver mode wakes a sleeping service on the wake interval", () => {
		const sleeping = { ...base, sleptAt: base.now - 14 * MINUTE };
		expect(decideMessagesRuntime(sleeping)).toBe(null);
		expect(
			decideMessagesRuntime({ ...sleeping, sleptAt: base.now - 15 * MINUTE }),
		).toBe("load");
	});
});
