import { describe, expect, mock, test } from "bun:test";
import { attachBrowserViewportZoom } from "./browser-viewport-zoom";

describe("attachBrowserViewportZoom", () => {
	test("hands each applied zoom to its owner after writing the transform", async () => {
		const reports = [
			{ scale: 2, x: 200, y: 150, width: 800, height: 600 },
			{ scale: 1, x: 0, y: 0, width: 800, height: 600 },
		];
		const target = new EventTarget();
		const webview = Object.assign(target, {
			offsetWidth: 800,
			offsetHeight: 600,
			style: { transform: "", transformOrigin: "", clipPath: "" },
			executeJavaScript: () => {
				const next = reports.shift();
				return next ? Promise.resolve(next) : new Promise(() => {});
			},
		});
		const onZoom = mock((_frame: unknown) => {
			expect(webview.style.transform).toBe(
				onZoom.mock.calls.length === 1
					? "translate(-200px, -150px) scale(2)"
					: "",
			);
		});
		const detach = attachBrowserViewportZoom(webview as never, onZoom);
		webview.dispatchEvent(new Event("dom-ready"));
		await new Promise((resolve) => setTimeout(resolve, 10));
		detach();
		expect(onZoom.mock.calls).toEqual([
			[{ scale: 2, left: 200, top: 150, width: 800, height: 600 }],
			[null],
		]);
	});
});
