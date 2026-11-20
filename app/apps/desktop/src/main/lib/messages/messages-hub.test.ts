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
		const listener = mock((_total: number) => {});
		hub.onUnreadChanged(listener);
		hub.claim(1);
		hub.reportUnread(2, 9);
		hub.reportUnread(1, 4);
		hub.reportUnread(1, 4);
		expect(hub.unread()).toBe(4);
		expect(listener.mock.calls).toEqual([[4]]);
	});

	test("clears the count when the owner window is gone", () => {
		const alive = new Set([1, 2]);
		const hub = createMessagesHub({ isWindowAlive: (id) => alive.has(id) });
		hub.claim(1);
		hub.reportUnread(1, 3);
		alive.delete(1);
		hub.claim(2);
		expect(hub.unread()).toBe(0);
	});
});
