import { describe, expect, test } from "bun:test";
import { createKeepAwake, type PowerSource } from "./keep-awake";

function fakes(onBattery: boolean) {
	const listeners = new Map<string, () => void>();
	let battery = onBattery;
	const power: PowerSource = {
		isOnBatteryPower: () => battery,
		on: (event, listener) => listeners.set(event, listener),
		off: (event) => listeners.delete(event),
	};
	const blocks = new Set<number>();
	let next = 0;
	const blocker = {
		start: () => {
			next += 1;
			blocks.add(next);
			return next;
		},
		stop: (id: number) => blocks.delete(id),
	};
	const plug = (plugged: boolean) => {
		battery = !plugged;
		listeners.get(plugged ? "on-ac" : "on-battery")?.();
	};
	return { power, blocker, blocks, plug, listeners };
}

describe("keep awake", () => {
	test("holds the Mac awake only while enabled and plugged in", () => {
		let enabled = true;
		const f = fakes(false);
		const keepAwake = createKeepAwake({
			power: f.power,
			blocker: f.blocker,
			enabled: () => enabled,
		});
		expect(keepAwake.state()).toEqual({
			enabled: true,
			active: true,
			onBattery: false,
		});

		f.plug(false);
		expect(f.blocks.size).toBe(0);
		f.plug(true);
		expect(f.blocks.size).toBe(1);

		enabled = false;
		keepAwake.refresh();
		expect(keepAwake.state().active).toBe(false);
		expect(f.blocks.size).toBe(0);
	});

	test("starts nothing on battery and cleans up on dispose", () => {
		const f = fakes(true);
		const keepAwake = createKeepAwake({
			power: f.power,
			blocker: f.blocker,
			enabled: () => true,
		});
		expect(f.blocks.size).toBe(0);
		f.plug(true);
		expect(f.blocks.size).toBe(1);

		keepAwake.dispose();
		expect(f.blocks.size).toBe(0);
		expect(f.listeners.size).toBe(0);
	});
});
