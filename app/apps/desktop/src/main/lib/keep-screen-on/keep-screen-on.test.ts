import { describe, expect, it } from "bun:test";
import { createKeepScreenOn } from "./keep-screen-on";

function fakeBlocker() {
	const held = new Set<number>();
	let next = 0;
	return {
		held,
		start(type: "prevent-display-sleep") {
			expect(type).toBe("prevent-display-sleep");
			next += 1;
			held.add(next);
			return next;
		},
		stop(id: number) {
			held.delete(id);
		},
	};
}

describe("createKeepScreenOn", () => {
	it("holds the display only while the setting is on", () => {
		const blocker = fakeBlocker();
		let enabled = false;
		const keep = createKeepScreenOn({ blocker, enabled: () => enabled });
		expect(keep.state()).toEqual({ enabled: false, active: false });
		expect(blocker.held.size).toBe(0);

		enabled = true;
		keep.refresh();
		keep.refresh();
		expect(keep.state()).toEqual({ enabled: true, active: true });
		expect(blocker.held.size).toBe(1);

		enabled = false;
		keep.refresh();
		expect(keep.state()).toEqual({ enabled: false, active: false });
		expect(blocker.held.size).toBe(0);
	});

	it("starts held when the setting was on at launch, and lets go on dispose", () => {
		const blocker = fakeBlocker();
		const keep = createKeepScreenOn({ blocker, enabled: () => true });
		expect(blocker.held.size).toBe(1);
		keep.dispose();
		expect(blocker.held.size).toBe(0);
	});
});
