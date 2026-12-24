import { describe, expect, it } from "bun:test";
import { closeTargetArea } from "./closeTargetArea";

describe("closeTargetArea", () => {
	const base = {
		coveredByLayer: false,
		sideEdge: "right" as const,
		rightOpen: true,
		activeArea: "right" as const,
	};

	it("acts on the focused area when no layer is open", () => {
		expect(closeTargetArea(base)).toBe("right");
		expect(closeTargetArea({ ...base, activeArea: "center" })).toBe("center");
		expect(closeTargetArea({ ...base, rightOpen: false })).toBe("center");
	});

	it("under a layer, acts only on the chat pane it leaves visible", () => {
		const covered = { ...base, coveredByLayer: true };
		expect(closeTargetArea(covered)).toBe("right");
		expect(closeTargetArea({ ...covered, activeArea: "center" })).toBeNull();
		expect(closeTargetArea({ ...covered, rightOpen: false })).toBeNull();
		// Left of the center, the panel is under the layer too.
		expect(closeTargetArea({ ...covered, sideEdge: "left" })).toBeNull();
	});
});
