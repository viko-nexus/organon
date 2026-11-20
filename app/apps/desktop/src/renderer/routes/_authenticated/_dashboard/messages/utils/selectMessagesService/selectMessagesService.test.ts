import { describe, expect, test } from "bun:test";
import { DEFAULT_MESSAGES_SETTINGS } from "shared/messages/settings";
import { selectMessagesService } from "./selectMessagesService";

const services = DEFAULT_MESSAGES_SETTINGS.services.map((service) => ({
	...service,
	enabled: service.id !== "whatsapp",
}));

describe("selectMessagesService", () => {
	test("opens the requested service when it is enabled", () => {
		expect(selectMessagesService(services, "googlechat-1", "telegram-1")).toBe(
			"googlechat-1",
		);
	});

	test("falls back to the last one, then the first enabled one", () => {
		expect(selectMessagesService(services, "whatsapp-1", "googlechat-1")).toBe(
			"googlechat-1",
		);
		expect(selectMessagesService(services, null, null)).toBe("telegram-1");
	});

	test("returns null when no service is enabled", () => {
		expect(
			selectMessagesService(
				services.map((service) => ({ ...service, enabled: false })),
				"telegram-1",
				null,
			),
		).toBeNull();
	});
});
