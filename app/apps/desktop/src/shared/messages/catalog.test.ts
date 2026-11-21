import { describe, expect, test } from "bun:test";
import {
	isMessagesPartition,
	MESSAGES_SERVICE_IDS,
	MESSAGES_SERVICES,
	messagesInstanceKey,
	messagesPartition,
	parseMessagesInstanceKey,
} from "./catalog";

describe("messages catalog", () => {
	test("lists WhatsApp, Telegram and Google Chat on their web addresses", () => {
		expect(MESSAGES_SERVICE_IDS).toEqual([
			"whatsapp",
			"telegram",
			"googlechat",
		]);
		expect(MESSAGES_SERVICES.whatsapp.url).toBe("https://web.whatsapp.com/");
		expect(MESSAGES_SERVICES.telegram.url).toBe("https://web.telegram.org/");
		expect(MESSAGES_SERVICES.googlechat.url).toBe("https://chat.google.com/");
	});

	test("gives each account of a service its own persistent partition", () => {
		expect(messagesPartition("whatsapp", 1)).toBe(
			"persist:messages-whatsapp-1",
		);
		expect(messagesPartition("telegram", 2)).toBe(
			"persist:messages-telegram-2",
		);
	});

	test("recognises only messages partitions", () => {
		expect(isMessagesPartition("persist:messages-googlechat-1")).toBe(true);
		expect(isMessagesPartition("persist:messages-unknown-1")).toBe(false);
		expect(isMessagesPartition("persist:browser")).toBe(false);
		expect(isMessagesPartition("persist:messages-whatsapp-0")).toBe(false);
	});

	test("round-trips an instance key", () => {
		const key = messagesInstanceKey("telegram", 1);
		expect(key).toBe("telegram-1");
		expect(parseMessagesInstanceKey(key)).toEqual({
			service: "telegram",
			account: 1,
		});
		expect(parseMessagesInstanceKey("slack-1")).toBeNull();
		expect(parseMessagesInstanceKey("telegram-x")).toBeNull();
	});
});
