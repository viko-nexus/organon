import { describe, expect, mock, test } from "bun:test";
import { runInNewContext } from "node:vm";
import { installNotificationShim } from "./notification-shim";
import { createNotificationsHandler } from "./notifications";

function mainWorld(
	displayNotification: (...args: unknown[]) => Promise<boolean>,
) {
	class OriginalNotification {}
	function ServiceWorkerRegistration() {}
	const window: Record<string, unknown> = {
		Notification: OriginalNotification,
		ServiceWorkerRegistration,
		organonMessages: { displayNotification },
	};
	window.window = window;
	runInNewContext(
		`(${installNotificationShim.toString()})("organonMessages")`,
		window,
	);
	return window as {
		Notification: {
			new (title: string, options?: unknown): { onclick: unknown };
			permission: string;
			requestPermission: () => Promise<string>;
		};
		ServiceWorkerRegistration: {
			prototype: { showNotification: (t: string, o: unknown) => void };
		};
	};
}

describe("installNotificationShim", () => {
	test("routes a page notification to the bridge with plain fields only", async () => {
		const display = mock(async () => false);
		const window = mainWorld(display);
		new window.Notification("Ana", {
			body: "Hi",
			tag: "chat-1",
			icon: "https://x/icon.png",
			data: { reply: () => {} },
		});
		expect(display).toHaveBeenCalledWith("Ana", {
			body: "Hi",
			tag: "chat-1",
			icon: "https://x/icon.png",
		});
		expect(window.Notification.permission).toBe("granted");
		expect(await window.Notification.requestPermission()).toBe("granted");
	});

	test("calls the page's click handler when the notification is clicked", async () => {
		let click: (value: boolean) => void = () => {};
		const window = mainWorld(
			() => new Promise<boolean>((resolve) => (click = resolve)),
		);
		const onclick = mock(() => {});
		const notification = new window.Notification("Ana");
		notification.onclick = onclick;
		click(true);
		await Promise.resolve();
		await Promise.resolve();
		expect(onclick).toHaveBeenCalledTimes(1);
	});

	test("sends service worker notifications the same way", () => {
		const display = mock(async () => false);
		const window = mainWorld(display);
		window.ServiceWorkerRegistration.prototype.showNotification("Group", {
			body: "New",
		});
		expect(display).toHaveBeenCalledWith("Group", { body: "New" });
	});
});

describe("createNotificationsHandler", () => {
	test("sends a notification to the host and resolves on click", async () => {
		const sendToHost = mock((_channel: string, _payload: unknown) => {});
		const handler = createNotificationsHandler(sendToHost);
		const shown = handler.display("Ana", { body: "Hi" });
		expect(sendToHost).toHaveBeenCalledWith("messages-notification", {
			id: 1,
			title: "Ana",
			body: "Hi",
		});
		handler.clicked(1);
		expect(await shown).toBe(true);
	});

	test("trims long text and forgets the oldest unclicked notifications", () => {
		const sendToHost = mock((_channel: string, _payload: unknown) => {});
		const handler = createNotificationsHandler(sendToHost, 2);
		handler.display("x".repeat(500), { body: "y".repeat(5000) });
		const [, payload] = sendToHost.mock.calls[0] as [
			string,
			{ title: string; body: string },
		];
		expect(payload.title).toHaveLength(200);
		expect(payload.body).toHaveLength(1000);
		handler.display("b", {});
		handler.display("c", {});
		expect(handler.pendingCount()).toBe(2);
	});
});
