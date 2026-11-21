import { describe, expect, test } from "bun:test";
import {
	BACKGROUND_WAKE_MS,
	decideMessagesRuntime,
	type RuntimeInput,
} from "./runtime-policy";

const MINUTE = 60_000;
const base: RuntimeInput = {
	enabled: true,
	mode: "saver",
	loaded: false,
	shown: false,
	now: 100 * MINUTE,
	activeSince: null,
	sleptAt: null,
	backgroundWake: false,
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

	test("a background wake sleeps again once the badge is checked", () => {
		expect(BACKGROUND_WAKE_MS).toBe(3 * MINUTE);
		const woke = {
			...base,
			loaded: true,
			backgroundWake: true,
			sleepAfterMs: 15 * MINUTE,
			activeSince: base.now - 2 * MINUTE,
		};
		expect(decideMessagesRuntime(woke)).toBe(null);
		expect(
			decideMessagesRuntime({ ...woke, activeSince: base.now - 3 * MINUTE }),
		).toBe("sleep");
	});

	test("a shorter idle time still applies to a background wake", () => {
		expect(
			decideMessagesRuntime({
				...base,
				loaded: true,
				backgroundWake: true,
				sleepAfterMs: 1 * MINUTE,
				activeSince: base.now - 1 * MINUTE,
			}),
		).toBe("sleep");
	});

	test("always-on services stay loaded after a background wake", () => {
		expect(
			decideMessagesRuntime({
				...base,
				mode: "always",
				loaded: true,
				backgroundWake: true,
				activeSince: base.now - 60 * MINUTE,
			}),
		).toBe(null);
	});
});
