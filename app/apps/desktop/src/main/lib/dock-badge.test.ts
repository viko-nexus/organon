import { describe, expect, mock, test } from "bun:test";
import { createDockBadge } from "./dock-badge";

describe("createDockBadge", () => {
	test("adds Messages and Mail to the app's own count", () => {
		const apply = mock((_count: number, _dot: boolean) => {});
		const badge = createDockBadge(apply);
		badge.setBase(2, true);
		badge.setSource("messages", 5, false);
		badge.setSource("mail", 3, false);
		badge.setBase(1, false);
		expect(apply.mock.calls).toEqual([
			[2, true],
			[7, true],
			[10, true],
			[9, false],
		]);
	});

	test("shows a dot when a source has only a dot", () => {
		const apply = mock((_count: number, _dot: boolean) => {});
		const badge = createDockBadge(apply);
		badge.setSource("messages", 0, true);
		expect(apply).toHaveBeenLastCalledWith(0, true);
	});
});
