import { describe, expect, mock, test } from "bun:test";
import type { MessagesWebviews } from "../messagesWebviews";
import { createServiceActions } from "./serviceActions";

function setup(options: { cacheBytes: number; loaded: boolean }) {
	const calls: string[] = [];
	let loaded = options.loaded;
	const webviews = {
		isLoaded: () => loaded,
		load: mock(async () => {
			calls.push("load");
			loaded = true;
		}),
		unload: mock(() => {
			calls.push("unload");
			loaded = false;
		}),
		reload: mock(() => {}),
	} as unknown as MessagesWebviews;
	const storage = {
		cacheBytes: mock(async () => options.cacheBytes),
		cleanCache: mock(async () => {
			calls.push("clean");
		}),
	};
	return { actions: createServiceActions(webviews, storage), calls, storage };
}

const settle = () => new Promise((resolve) => setTimeout(resolve, 0));

describe("service actions", () => {
	test("waking cleans the cache first when it is over the limit", async () => {
		const { actions, calls } = setup({
			cacheBytes: 600_000_000,
			loaded: false,
		});
		actions.wake("whatsapp-1", 500);
		await settle();
		expect(calls).toEqual(["clean", "load"]);
	});

	test("waking leaves a small cache alone, and auto clean off skips the check", async () => {
		const small = setup({ cacheBytes: 10_000_000, loaded: false });
		small.actions.wake("whatsapp-1", 500);
		await settle();
		expect(small.calls).toEqual(["load"]);
		const off = setup({ cacheBytes: 9_000_000_000, loaded: false });
		off.actions.wake("whatsapp-1", null);
		await settle();
		expect(off.calls).toEqual(["load"]);
		expect(off.storage.cacheBytes).not.toHaveBeenCalled();
	});

	test("cleaning closes an open page first and opens it again", async () => {
		const { actions, calls } = setup({ cacheBytes: 0, loaded: true });
		await actions.cleanCache("telegram-2");
		await settle();
		expect(calls).toEqual(["unload", "clean", "load"]);
	});
});
