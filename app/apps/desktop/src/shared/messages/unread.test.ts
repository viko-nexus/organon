import { describe, expect, test } from "bun:test";
import { DEFAULT_MESSAGES_SETTINGS } from "./settings";
import { messagesBadgeState, serviceBadge } from "./unread";

const [whatsapp, telegram] = DEFAULT_MESSAGES_SETTINGS.services;
if (!whatsapp || !telegram) throw new Error("no default services");

describe("serviceBadge", () => {
	test("counts direct chats, and shows a dot for group messages alone", () => {
		expect(
			serviceBadge({ direct: 2, indirect: 5 }, "direct", telegram),
		).toEqual({ count: 2, dot: true });
		expect(
			serviceBadge({ direct: 0, indirect: 5 }, "direct", telegram),
		).toEqual({ count: 0, dot: true });
		expect(serviceBadge(undefined, "direct", telegram)).toEqual({
			count: 0,
			dot: false,
		});
	});

	test("counts groups as well when asked, with no dot", () => {
		expect(serviceBadge({ direct: 2, indirect: 5 }, "all", telegram)).toEqual({
			count: 7,
			dot: false,
		});
	});

	test("gives no dot for muted WhatsApp chats", () => {
		expect(
			serviceBadge({ direct: 0, indirect: 3 }, "direct", whatsapp),
		).toEqual({ count: 0, dot: false });
	});
});

describe("messagesBadgeState", () => {
	test("adds the enabled services and skips disabled ones", () => {
		const settings = {
			...DEFAULT_MESSAGES_SETTINGS,
			services: DEFAULT_MESSAGES_SETTINGS.services.map((s) => ({
				...s,
				enabled: s.id !== "whatsapp",
			})),
		};
		expect(
			messagesBadgeState(settings, {
				"whatsapp-1": { direct: 9, indirect: 0 },
				"telegram-1": { direct: 1, indirect: 0 },
				"googlechat-1": { direct: 0, indirect: 2 },
			}),
		).toEqual({ count: 1, dot: true });
	});
});
