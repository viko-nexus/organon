import { describe, expect, mock, test } from "bun:test";
import { createMessagesHub } from "./messages-hub";

describe("createMessagesHub", () => {
	test("lets one window run Messages until it closes", () => {
		const alive = new Set([1, 2]);
		const hub = createMessagesHub({ isWindowAlive: (id) => alive.has(id) });
		expect(hub.claim(1)).toBe(true);
		expect(hub.claim(2)).toBe(false);
		expect(hub.claim(1)).toBe(true);
		alive.delete(1);
		expect(hub.claim(2)).toBe(true);
		expect(hub.ownerId()).toBe(2);
	});

	test("takes unread counts from the owner only and announces the total", () => {
		const hub = createMessagesHub({ isWindowAlive: () => true });
		const listener = mock((_state: { count: number; dot: boolean }) => {});
		hub.onUnreadChanged(listener);
		hub.claim(1);
		hub.reportUnread(2, { count: 9, dot: false });
		hub.reportUnread(1, { count: 4, dot: true });
		hub.reportUnread(1, { count: 4, dot: true });
		expect(hub.unread()).toEqual({ count: 4, dot: true });
		expect(listener.mock.calls).toEqual([[{ count: 4, dot: true }]]);
	});

	test("clears the count when the owner window is gone", () => {
		const alive = new Set([1, 2]);
		const hub = createMessagesHub({ isWindowAlive: (id) => alive.has(id) });
		hub.claim(1);
		hub.reportUnread(1, { count: 3, dot: true });
		alive.delete(1);
		hub.claim(2);
		expect(hub.unread()).toEqual({ count: 0, dot: false });
	});
});
