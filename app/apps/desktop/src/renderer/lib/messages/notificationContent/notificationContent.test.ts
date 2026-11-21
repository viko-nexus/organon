import { describe, expect, test } from "bun:test";
import { DEFAULT_MESSAGES_SETTINGS } from "shared/messages/settings";
import { notificationContent } from "./notificationContent";

const [firstService] = DEFAULT_MESSAGES_SETTINGS.services;
if (!firstService) throw new Error("no default service");
const whatsapp = { ...firstService, enabled: true };
const note = { id: 1, title: "Ana", body: "See you at 5" };

describe("notificationContent", () => {
	test("shows the sender and text under the account name, with sound", () => {
		expect(
			notificationContent(whatsapp, note, {
				serviceName: "WA Kantor",
				hiddenBody: "New message",
			}),
		).toEqual({
			title: "Ana",
			subtitle: "WA Kantor",
			body: "See you at 5",
			silent: false,
		});
	});

	test("hides the sender and text when previews are off", () => {
		expect(
			notificationContent(
				{ ...whatsapp, showPreview: false, sound: false },
				note,
				{ serviceName: "Work chat", hiddenBody: "New message" },
			),
		).toEqual({ title: "Work chat", body: "New message", silent: true });
	});

	test("shows nothing for a service with notifications off or disabled", () => {
		const labels = { serviceName: "WhatsApp", hiddenBody: "New message" };
		expect(
			notificationContent({ ...whatsapp, notifications: false }, note, labels),
		).toBeNull();
		expect(
			notificationContent({ ...whatsapp, enabled: false }, note, labels),
		).toBeNull();
	});
});
