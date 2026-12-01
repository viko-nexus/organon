import { expect, test } from "bun:test";
import { HIDDEN_PAGE_SLEEP_MS, hiddenPagesAsleep } from "./hiddenPagesAsleep";

test("a page hidden for ten minutes sleeps; the shown one never does", () => {
	const hiddenSince = new Map<string, number>();
	const at = (minutes: number) => minutes * 60_000;
	expect([...hiddenPagesAsleep(hiddenSince, ["a", "b"], "a", at(0))]).toEqual(
		[],
	);
	expect([...hiddenPagesAsleep(hiddenSince, ["a", "b"], "a", at(9))]).toEqual(
		[],
	);
	expect([...hiddenPagesAsleep(hiddenSince, ["a", "b"], "a", at(10))]).toEqual([
		"b",
	]);
	// Shown again: awake; the page now hidden starts its own clock.
	expect([...hiddenPagesAsleep(hiddenSince, ["a", "b"], "b", at(11))]).toEqual(
		[],
	);
	expect([...hiddenPagesAsleep(hiddenSince, ["a", "b"], "b", at(21))]).toEqual([
		"a",
	]);
	expect([...hiddenPagesAsleep(hiddenSince, ["a", "b"], "a", at(22))]).toEqual(
		[],
	);
	// A closed page is forgotten.
	hiddenPagesAsleep(hiddenSince, ["a"], "a", at(13));
	expect(hiddenSince.has("b")).toBe(false);
	expect(HIDDEN_PAGE_SLEEP_MS).toBe(at(10));
});
