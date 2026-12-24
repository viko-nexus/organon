import { describe, expect, test } from "bun:test";
import { visibleClipPath } from "./visibleClipPath";

const box = { top: 0, left: 100, width: 400, height: 300 };

describe("visibleClipPath", () => {
	test("leaves a fully visible webview unclipped", () => {
		expect(
			visibleClipPath(box, [{ top: 0, left: 0, width: 1000, height: 800 }]),
		).toBe("");
	});

	test("trims the part a sliding panel has not revealed yet", () => {
		expect(
			visibleClipPath(box, [{ top: 0, left: 350, width: 650, height: 800 }]),
		).toBe("inset(0px 0px 0px 250px)");
	});

	test("hides the webview when its container has no width", () => {
		expect(
			visibleClipPath(box, [{ top: 0, left: 500, width: 0, height: 800 }]),
		).toBe("inset(50%)");
	});

	describe("with an occluder", () => {
		// box spans x 100..500, y 0..300.
		test("cuts away a full-height layer over its left part", () => {
			expect(
				visibleClipPath(
					box,
					[],
					[{ top: 0, left: 0, width: 300, height: 300 }],
				),
			).toBe("inset(0px 0px 0px 200px)");
		});

		test("cuts away a full-height layer over its right part", () => {
			expect(
				visibleClipPath(
					box,
					[],
					[{ top: -10, left: 400, width: 500, height: 400 }],
				),
			).toBe("inset(0px 100px 0px 0px)");
		});

		test("hides it under a layer that covers all of it", () => {
			expect(
				visibleClipPath(
					box,
					[],
					[{ top: 0, left: 0, width: 1000, height: 300 }],
				),
			).toBe("inset(50%)");
		});

		test("hides it when the cut would leave no rectangle", () => {
			expect(
				visibleClipPath(
					box,
					[],
					[{ top: 0, left: 200, width: 100, height: 300 }],
				),
			).toBe("inset(50%)");
			expect(
				visibleClipPath(
					box,
					[],
					[{ top: 50, left: 0, width: 300, height: 100 }],
				),
			).toBe("inset(50%)");
		});

		test("ignores an occluder beside it", () => {
			expect(
				visibleClipPath(
					box,
					[],
					[{ top: 0, left: 0, width: 100, height: 300 }],
				),
			).toBe("");
		});
	});
	describe("with a pinch zoom", () => {
		// What applyPageViewportZoom writes for scale 2 at (200, 150) on an
		// 800x600 webview: translate(-200px, -150px) scale(2).
		const zoomed = { scale: 2, left: 200, top: 150, width: 800, height: 600 };
		const full = { top: 0, left: 0, width: 800, height: 600 };

		test("keeps the zoom's own clip when nothing else cuts the webview", () => {
			expect(visibleClipPath(full, [], [], zoomed)).toBe(
				"inset(75px 300px 225px 100px)",
			);
		});

		test("keeps an occluder cut out of a zoomed webview", () => {
			// Screen x 400..800 stays visible: local x (400 + 200) / 2 = 300 on.
			expect(
				visibleClipPath(
					full,
					[],
					[{ top: 0, left: 0, width: 400, height: 600 }],
					zoomed,
				),
			).toBe("inset(75px 300px 225px 300px)");
		});

		test("still hides a webview with nothing visible", () => {
			expect(
				visibleClipPath(
					full,
					[{ top: 0, left: 800, width: 0, height: 600 }],
					[],
					zoomed,
				),
			).toBe("inset(50%)");
		});
	});
});
