import { describe, expect, it } from "bun:test";
import { usePageLayerStore } from "./store";

describe("usePageLayerStore widths", () => {
	it("remembers a width per page and forgets it on reset", () => {
		const { setWidth, resetWidth } = usePageLayerStore.getState();
		setWidth("mail", 640.4);
		setWidth("servers", 500);
		expect(usePageLayerStore.getState().widths).toMatchObject({
			mail: 640,
			servers: 500,
		});

		resetWidth("mail");
		expect(usePageLayerStore.getState().widths.mail).toBeUndefined();
		expect(usePageLayerStore.getState().widths.servers).toBe(500);
	});

	it("saves the widths but not the workspace kept under the layer", () => {
		usePageLayerStore.getState().setBackgroundWorkspaceId("w1");
		usePageLayerStore.getState().setWidth("usage", 700);
		const saved = JSON.parse(localStorage.getItem("page-layer") ?? "{}");
		expect(saved.state.widths.usage).toBe(700);
		expect(saved.state.backgroundWorkspaceId).toBeUndefined();
	});

	it("opens every page as a layer until set otherwise", () => {
		expect(usePageLayerStore.getState().openModes).toEqual({});
		usePageLayerStore.getState().setOpenMode("mail", "fullPage");
		expect(usePageLayerStore.getState().openModes).toEqual({
			mail: "fullPage",
		});
		const saved = JSON.parse(localStorage.getItem("page-layer") ?? "{}");
		expect(saved.state.openModes.mail).toBe("fullPage");
	});
});
