import { describe, expect, it } from "bun:test";
import { resolveLayerMode } from "./layerMode";

describe("resolveLayerMode", () => {
	it("opens a page the way it is set to open", () => {
		expect(resolveLayerMode("mail", "layer", null)).toBe("layer");
		expect(resolveLayerMode("mail", "fullPage", null)).toBe("fullPage");
	});

	it("follows the ⤢ choice made on the open page only", () => {
		const override = { page: "mail", mode: "fullPage" } as const;
		expect(resolveLayerMode("mail", "layer", override)).toBe("fullPage");
		expect(resolveLayerMode("servers", "layer", override)).toBe("layer");
	});
});
