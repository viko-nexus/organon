import { describe, expect, test } from "bun:test";
import {
	BACKGROUND_WAKE_MS,
	decideMessagesRuntime,
	type RuntimeInput,
	UNREAD_WAKE_MS,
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
	hasUnread: false,
	returnedAt: null,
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

	test("checks a sleeping service with unread messages more often", () => {
		const asleep = { ...base, sleptAt: base.now - UNREAD_WAKE_MS };
		expect(decideMessagesRuntime(asleep)).toBe(null);
		expect(decideMessagesRuntime({ ...asleep, hasUnread: true })).toBe("load");
		expect(
			decideMessagesRuntime({
				...asleep,
				hasUnread: true,
				sleptAt: base.now - UNREAD_WAKE_MS + 1,
			}),
		).toBe(null);
	});

	test("checks a sleeping service with unread messages when the user comes back", () => {
		const asleep = {
			...base,
			hasUnread: true,
			sleptAt: base.now - 2 * MINUTE,
		};
		expect(decideMessagesRuntime(asleep)).toBe(null);
		expect(
			decideMessagesRuntime({ ...asleep, returnedAt: base.now - MINUTE }),
		).toBe("load");
		expect(
			decideMessagesRuntime({ ...asleep, returnedAt: base.now - 3 * MINUTE }),
		).toBe(null);
		expect(
			decideMessagesRuntime({
				...asleep,
				hasUnread: false,
				returnedAt: base.now - MINUTE,
			}),
		).toBe(null);
		expect(
			decideMessagesRuntime({
				...asleep,
				sleptAt: base.now - 30_000,
				returnedAt: base.now - 1_000,
			}),
		).toBe(null);
		expect(
			decideMessagesRuntime({
				...asleep,
				mode: "manual",
				returnedAt: base.now - MINUTE,
			}),
		).toBe(null);
	});

	test("does not wake on a return that came less than a minute after the sleep", () => {
		expect(
			decideMessagesRuntime({
				...base,
				hasUnread: true,
				sleptAt: base.now - 90_000,
				returnedAt: base.now - 80_000,
			}),
		).toBe(null);
	});
});
