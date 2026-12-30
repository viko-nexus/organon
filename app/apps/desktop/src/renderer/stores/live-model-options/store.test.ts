import { expect, test } from "bun:test";
import { useLiveModelOptionsStore } from "./store";

test("the live picker is on by default", () => {
	expect(useLiveModelOptionsStore.getInitialState().enabled).toBe(true);
});

test("a picker saved off stays off", () => {
	const merge = useLiveModelOptionsStore.persist.getOptions().merge;
	const merged = merge?.(
		{ enabled: false },
		useLiveModelOptionsStore.getInitialState(),
	) as ReturnType<typeof useLiveModelOptionsStore.getState>;
	expect(merged.enabled).toBe(false);
});
