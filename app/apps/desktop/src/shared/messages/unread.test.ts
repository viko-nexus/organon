import { describe, expect, test } from "bun:test";
import { DEFAULT_MESSAGES_SETTINGS } from "./settings";
import { serviceUnread, totalUnread } from "./unread";

describe("serviceUnread", () => {
	test("counts direct messages only, or groups as well", () => {
		const badge = { direct: 2, indirect: 5 };
		expect(serviceUnread(badge, "direct")).toBe(2);
		expect(serviceUnread(badge, "all")).toBe(7);
		expect(serviceUnread(undefined, "all")).toBe(0);
	});
});

describe("totalUnread", () => {
	test("adds the enabled services and skips disabled ones", () => {
		const settings = {
			...DEFAULT_MESSAGES_SETTINGS,
			badgeScope: "all" as const,
			services: DEFAULT_MESSAGES_SETTINGS.services.map((s) => ({
				...s,
				enabled: s.id !== "telegram",
			})),
		};
		const badges = {
			"whatsapp-1": { direct: 1, indirect: 2 },
			"telegram-1": { direct: 10, indirect: 10 },
			"googlechat-1": { direct: 3, indirect: 0 },
		};
		expect(totalUnread(settings, badges)).toBe(6);
	});
});
