import { describe, expect, it } from "bun:test";
import { layerWidth } from "./layerWidth";
import { usePageLayerStore } from "./store";

describe("usePageLayerStore widths", () => {
	it("keeps one width for every page, clamped per page without saving it", () => {
		usePageLayerStore.getState().setWidth(640.4);
		const saved = () => usePageLayerStore.getState().width ?? undefined;
		// Dragged on Mail, opened on Pull requests: the same width.
		expect(layerWidth(saved(), 1000).width).toBe(640);
		// Mail opens at its own minimum; the shared width stays.
		expect(layerWidth(saved(), 1000, 800).width).toBe(800);
		// A narrower window clamps it, and the shared width stays.
		expect(layerWidth(saved(), 500).width).toBe(500);
		expect(usePageLayerStore.getState().width).toBe(640);
		usePageLayerStore.getState().resetWidth();
		expect(usePageLayerStore.getState().width).toBeNull();
		expect(layerWidth(saved(), 1000).width).toBe(1000);
	});

	it("saves the width and the workspace kept under the layer", () => {
		usePageLayerStore.getState().setBackgroundWorkspaceId("w1");
		usePageLayerStore.getState().setWidth(700);
		const saved = JSON.parse(localStorage.getItem("page-layer") ?? "{}");
		expect(saved.state.width).toBe(700);
		expect(saved.state.backgroundWorkspaceId).toBe("w1");
	});

	it("drops the old per-page widths for the default width", async () => {
		localStorage.setItem(
			"page-layer",
			JSON.stringify({
				state: {
					openModes: { mail: "fullPage" },
					widths: { mail: 640, usage: 700 },
					backgroundWorkspaceId: "w2",
				},
				version: 0,
			}),
		);
		await usePageLayerStore.persist.rehydrate();
		const state = usePageLayerStore.getState() as unknown as Record<
			string,
			unknown
		>;
		expect(state.width).toBeNull();
		expect(state.widths).toBeUndefined();
		expect(state.openModes).toEqual({ mail: "fullPage" });
		expect(state.backgroundWorkspaceId).toBe("w2");
		usePageLayerStore.setState({ openModes: {} });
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
