import { beforeEach, describe, expect, test } from "bun:test";
import { useLaptopPanelStore } from "./index";

const state = () => useLaptopPanelStore.getState();

describe("laptop panel store", () => {
	beforeEach(() => {
		useLaptopPanelStore.setState({ isOpen: false, tabs: [], activeId: null });
	});

	test("opening an empty panel starts on a new tab, and hiding keeps the tabs", () => {
		state().toggle();
		expect(state().isOpen).toBe(true);
		expect(state().tabs.map((tab) => tab.kind)).toEqual(["new"]);
		const [first] = state().tabs;
		if (!first) throw new Error("no tab");
		state().choose(first.id, "browser", { url: "https://example.test" });
		state().toggle();
		expect(state().isOpen).toBe(false);
		state().toggle();
		expect(state().tabs).toEqual([
			{ id: first.id, kind: "browser", url: "https://example.test" },
		]);
	});

	test("closing the active tab activates its neighbour; the last one hides the panel", () => {
		state().toggle();
		state().openTab("new");
		state().openTab("new");
		const [a, b, c] = state().tabs.map((tab) => tab.id);
		state().activate(b as string);
		state().close(b as string);
		expect(state().activeId).toBe(c ?? null);
		state().close(c as string);
		expect(state().activeId).toBe(a ?? null);
		state().close(a as string);
		expect(state()).toMatchObject({ tabs: [], activeId: null, isOpen: false });
	});
});
