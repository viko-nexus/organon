import { describe, expect, mock, test } from "bun:test";
import { createDockBadge } from "./dock-badge";

describe("createDockBadge", () => {
	test("adds the Messages unread count to the app's own count", () => {
		const apply = mock((_count: number, _dot: boolean) => {});
		const badge = createDockBadge(apply);
		badge.setBase(2, true);
		badge.setMessages(5, false);
		badge.setBase(1, false);
		expect(apply.mock.calls).toEqual([
			[2, true],
			[7, true],
			[6, false],
		]);
	});

	test("shows a dot when Messages has only group messages", () => {
		const apply = mock((_count: number, _dot: boolean) => {});
		const badge = createDockBadge(apply);
		badge.setMessages(0, true);
		expect(apply).toHaveBeenLastCalledWith(0, true);
	});
});
