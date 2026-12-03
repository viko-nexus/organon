import { describe, expect, test } from "bun:test";
import { watchRendererIpc } from "./renderer-ipc-watchdog";

function fakeContents(answers: () => boolean) {
	let onLoad: (() => void) | undefined;
	return {
		executeJavaScript: () =>
			answers() ? Promise.resolve(0) : new Promise<never>(() => {}),
		isDestroyed: () => false,
		isLoading: () => false,
		isDevToolsOpened: () => false,
		on: (_event: "did-finish-load", listener: () => void) => {
			onLoad = listener;
		},
		off: () => {
			onLoad = undefined;
		},
		load: () => onLoad?.(),
	};
}

const wait = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));
const timing = { intervalMs: 5, timeoutMs: 5, misses: 2 };

describe("watchRendererIpc", () => {
	test("reports a renderer that stops answering once, and again after a reload", async () => {
		let dead = 0;
		const contents = fakeContents(() => false);
		const stop = watchRendererIpc(contents as never, {
			...timing,
			onDead: () => dead++,
		});
		await wait(80);
		expect(dead).toBe(1);
		contents.load();
		await wait(80);
		stop();
		expect(dead).toBe(2);
	});

	test("stays quiet while the renderer answers", async () => {
		let dead = 0;
		const stop = watchRendererIpc(fakeContents(() => true) as never, {
			...timing,
			onDead: () => dead++,
		});
		await wait(60);
		stop();
		expect(dead).toBe(0);
	});
});
