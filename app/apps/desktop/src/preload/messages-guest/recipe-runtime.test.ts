import { describe, expect, mock, test } from "bun:test";
import { createRecipeRuntime, safeParseInt } from "./recipe-runtime";

function makeHost() {
	return {
		sendToHost: mock((_channel: string, _payload: unknown) => {}),
		insertCSS: mock((_css: string) => {}),
		runInMainWorld: mock((_func: () => void) => {}),
		blobToDataUrl: mock(async (_url: string) => "data:image/png;base64,AAAA"),
	};
}

describe("safeParseInt", () => {
	test("parses counts and turns everything else into 0", () => {
		expect(safeParseInt("12")).toBe(12);
		expect(safeParseInt(7)).toBe(7);
		expect(safeParseInt(" 3 ")).toBe(3);
		expect(safeParseInt("99+")).toBe(99);
		expect(safeParseInt("abc")).toBe(0);
		expect(safeParseInt(null)).toBe(0);
		expect(safeParseInt(undefined)).toBe(0);
		expect(safeParseInt(-4)).toBe(0);
	});
});

describe("createRecipeRuntime", () => {
	test("runs the recipe loop on each poll", () => {
		const runtime = createRecipeRuntime(makeHost());
		const loop = mock(() => {});
		runtime.api.loop(loop);
		runtime.poll();
		runtime.poll();
		expect(loop).toHaveBeenCalledTimes(2);
	});

	test("sends a badge to the host only when it changes", () => {
		const host = makeHost();
		const runtime = createRecipeRuntime(host);
		runtime.api.setBadge("2", 5);
		runtime.api.setBadge(2, "5");
		runtime.api.setBadge(3, 5);
		expect(host.sendToHost.mock.calls).toEqual([
			["messages-badge", { direct: 2, indirect: 5, signedIn: null }],
			["messages-badge", { direct: 3, indirect: 5, signedIn: null }],
		]);
	});

	test("reports the sign-in state with the badge", () => {
		const host = makeHost();
		const runtime = createRecipeRuntime(host);
		runtime.api.setSignedIn(false);
		expect(host.sendToHost).toHaveBeenLastCalledWith("messages-badge", {
			direct: 0,
			indirect: 0,
			signedIn: false,
		});
	});

	test("keeps a failing loop from stopping later polls", () => {
		const runtime = createRecipeRuntime(makeHost());
		let calls = 0;
		runtime.api.loop(() => {
			calls += 1;
			throw new Error("selector changed");
		});
		expect(() => runtime.poll()).not.toThrow();
		runtime.poll();
		expect(calls).toBe(2);
	});

	test("passes CSS and main-world scripts to the host", () => {
		const host = makeHost();
		const runtime = createRecipeRuntime(host);
		const script = () => {};
		runtime.api.injectCSS("body{}");
		runtime.api.injectMainWorld(script);
		expect(host.insertCSS).toHaveBeenCalledWith("body{}");
		expect(host.runInMainWorld).toHaveBeenCalledWith(script);
	});

	test("sends the account photo once per change", async () => {
		const host = makeHost();
		const runtime = createRecipeRuntime(host);
		runtime.api.setAvatar("https://pps.whatsapp.net/p.jpg");
		runtime.api.setAvatar("https://pps.whatsapp.net/p.jpg");
		runtime.api.setAvatar(null);
		await Promise.resolve();
		expect(
			host.sendToHost.mock.calls.filter(
				([channel]) => channel === "messages-avatar",
			),
		).toEqual([
			["messages-avatar", { source: "https://pps.whatsapp.net/p.jpg" }],
		]);
	});

	test("turns a blob photo into data before sending it", async () => {
		const host = makeHost();
		const runtime = createRecipeRuntime(host);
		runtime.api.setAvatar("blob:https://web.telegram.org/1234");
		await new Promise((resolve) => setTimeout(resolve, 0));
		expect(host.blobToDataUrl).toHaveBeenCalledWith(
			"blob:https://web.telegram.org/1234",
		);
		expect(host.sendToHost).toHaveBeenLastCalledWith("messages-avatar", {
			source: "data:image/png;base64,AAAA",
		});
	});
});
