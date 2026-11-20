import { describe, expect, test } from "bun:test";
import {
	DEFAULT_MESSAGES_SETTINGS,
	moveMessagesService,
	normalizeMessagesSettings,
	serviceDisplayName,
} from "./settings";

describe("serviceDisplayName", () => {
	test("uses the custom name, else the service name", () => {
		const [whatsapp] = DEFAULT_MESSAGES_SETTINGS.services;
		if (!whatsapp) throw new Error("no default service");
		expect(serviceDisplayName(whatsapp)).toBe("WhatsApp");
		expect(serviceDisplayName({ ...whatsapp, name: "Office" })).toBe("Office");
	});
});

describe("normalizeMessagesSettings", () => {
	test("returns the defaults for missing or broken input", () => {
		expect(normalizeMessagesSettings(undefined)).toEqual(
			DEFAULT_MESSAGES_SETTINGS,
		);
		expect(normalizeMessagesSettings("nonsense")).toEqual(
			DEFAULT_MESSAGES_SETTINGS,
		);
	});

	test("defaults keep every service off, in saver mode, with notifications on", () => {
		expect(DEFAULT_MESSAGES_SETTINGS.services.map((s) => s.id)).toEqual([
			"whatsapp",
			"telegram",
			"googlechat",
		]);
		for (const service of DEFAULT_MESSAGES_SETTINGS.services) {
			expect(service).toMatchObject({
				account: 1,
				enabled: false,
				name: null,
				mode: "saver",
				notifications: true,
				sound: true,
				showPreview: true,
			});
		}
		expect(DEFAULT_MESSAGES_SETTINGS).toMatchObject({
			showInSidebar: true,
			badgeScope: "direct",
			sleepAfterMinutes: 5,
			wakeEveryMinutes: 15,
		});
	});

	test("keeps the saved order and fills in services the file lacks", () => {
		const result = normalizeMessagesSettings({
			services: [
				{ id: "googlechat", account: 1, enabled: true },
				{ id: "whatsapp", account: 1, mode: "always" },
			],
		});
		expect(result.services.map((s) => s.id)).toEqual([
			"googlechat",
			"whatsapp",
			"telegram",
		]);
		expect(result.services[0]).toMatchObject({ enabled: true, mode: "saver" });
		expect(result.services[1]).toMatchObject({
			enabled: false,
			mode: "always",
		});
	});

	test("drops unknown and duplicate services and invalid values", () => {
		const result = normalizeMessagesSettings({
			badgeScope: "everything",
			sleepAfterMinutes: -3,
			wakeEveryMinutes: 99999,
			services: [
				{ id: "slack", account: 1 },
				{ id: "telegram", account: 1, mode: "turbo", name: "  Work  " },
				{ id: "telegram", account: 1, enabled: true },
			],
		});
		expect(result.badgeScope).toBe("direct");
		expect(result.sleepAfterMinutes).toBe(1);
		expect(result.wakeEveryMinutes).toBe(1440);
		expect(result.services.filter((s) => s.id === "telegram")).toHaveLength(1);
		expect(result.services[0]).toMatchObject({
			id: "telegram",
			mode: "saver",
			name: "Work",
			enabled: false,
		});
	});
});

describe("moveMessagesService", () => {
	test("moves a service to the index of another", () => {
		const moved = moveMessagesService(
			DEFAULT_MESSAGES_SETTINGS,
			"googlechat-1",
			"whatsapp-1",
		);
		expect(moved.services.map((s) => s.id)).toEqual([
			"googlechat",
			"whatsapp",
			"telegram",
		]);
	});

	test("leaves the order alone for an unknown key", () => {
		expect(
			moveMessagesService(DEFAULT_MESSAGES_SETTINGS, "slack-1", "whatsapp-1"),
		).toBe(DEFAULT_MESSAGES_SETTINGS);
	});
});
