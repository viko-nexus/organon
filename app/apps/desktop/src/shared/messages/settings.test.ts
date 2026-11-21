import { describe, expect, test } from "bun:test";
import { MESSAGES_MAX_ACCOUNTS } from "./catalog";
import {
	addMessagesAccount,
	DEFAULT_MESSAGES_SETTINGS,
	moveMessagesService,
	nextAccountSlot,
	normalizeMessagesSettings,
	removeMessagesAccount,
	serviceDisplayName,
	serviceKey,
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

describe("more than one account", () => {
	const withWhatsApp = (accounts: number[], enabled = true) =>
		normalizeMessagesSettings({
			services: accounts.map((account) => ({
				id: "whatsapp",
				account,
				enabled,
			})),
		});

	test("keeps extra accounts and names them by number", () => {
		const settings = withWhatsApp([1, 2]);
		const second = settings.services.find((s) => s.account === 2);
		expect(second).toMatchObject({ id: "whatsapp", enabled: true });
		if (!second) throw new Error("no second account");
		expect(serviceDisplayName(second)).toBe("WhatsApp 2");
	});

	test("drops accounts above the limit and fills in account 1", () => {
		const settings = withWhatsApp([2, MESSAGES_MAX_ACCOUNTS + 1]);
		expect(
			settings.services
				.filter((s) => s.id === "whatsapp")
				.map((s) => s.account)
				.sort(),
		).toEqual([1, 2]);
	});

	test("adding turns on account 1 first", () => {
		const result = addMessagesAccount(DEFAULT_MESSAGES_SETTINGS, "whatsapp");
		expect(result?.key).toBe("whatsapp-1");
		expect(
			result?.settings.services.find((s) => serviceKey(s) === "whatsapp-1")
				?.enabled,
		).toBe(true);
	});

	test("adding next creates account 2 right after the last WhatsApp", () => {
		const result = addMessagesAccount(withWhatsApp([1]), "whatsapp");
		expect(result?.key).toBe("whatsapp-2");
		expect(result?.settings.services.map(serviceKey)).toEqual([
			"whatsapp-1",
			"whatsapp-2",
			"telegram-1",
			"googlechat-1",
		]);
	});

	test("adding turns on a switched-off extra account before making a new one", () => {
		const settings = normalizeMessagesSettings({
			services: [
				{ id: "whatsapp", account: 1, enabled: true },
				{ id: "whatsapp", account: 2, enabled: false },
			],
		});
		expect(addMessagesAccount(settings, "whatsapp")?.key).toBe("whatsapp-2");
	});

	test("adding stops at the limit", () => {
		const full = withWhatsApp(
			Array.from({ length: MESSAGES_MAX_ACCOUNTS }, (_, index) => index + 1),
		);
		expect(addMessagesAccount(full, "whatsapp")).toBeNull();
	});

	test("removing deletes an extra account and only switches off account 1", () => {
		const settings = withWhatsApp([1, 2]);
		const withoutSecond = removeMessagesAccount(settings, "whatsapp-2");
		expect(withoutSecond.services.map(serviceKey)).not.toContain("whatsapp-2");
		const firstOff = removeMessagesAccount(settings, "whatsapp-1");
		expect(
			firstOff.services.find((s) => serviceKey(s) === "whatsapp-1")?.enabled,
		).toBe(false);
	});
});

describe("nextAccountSlot", () => {
	test("tells whether adding turns on the first account, another one, or none", () => {
		expect(
			nextAccountSlot(DEFAULT_MESSAGES_SETTINGS.services, "whatsapp"),
		).toBe("first");
		const one = normalizeMessagesSettings({
			services: [{ id: "whatsapp", account: 1, enabled: true }],
		});
		expect(nextAccountSlot(one.services, "whatsapp")).toBe("another");
		const full = normalizeMessagesSettings({
			services: Array.from({ length: MESSAGES_MAX_ACCOUNTS }, (_, i) => ({
				id: "whatsapp",
				account: i + 1,
				enabled: true,
			})),
		});
		expect(nextAccountSlot(full.services, "whatsapp")).toBe("full");
	});
});

describe("autoCleanCacheMb", () => {
	test("defaults to 500 MB, keeps off as null, and bounds other values", () => {
		expect(DEFAULT_MESSAGES_SETTINGS.autoCleanCacheMb).toBe(500);
		expect(normalizeMessagesSettings({}).autoCleanCacheMb).toBe(500);
		expect(
			normalizeMessagesSettings({ autoCleanCacheMb: null }).autoCleanCacheMb,
		).toBeNull();
		expect(
			normalizeMessagesSettings({ autoCleanCacheMb: 5 }).autoCleanCacheMb,
		).toBe(100);
		expect(
			normalizeMessagesSettings({ autoCleanCacheMb: "lots" }).autoCleanCacheMb,
		).toBe(500);
	});
});
