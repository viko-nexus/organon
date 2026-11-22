import { describe, expect, test } from "bun:test";
import { EMPTY_MESSAGES_RUNTIME } from "renderer/stores/messages-runtime";
import { DEFAULT_MESSAGES_SETTINGS } from "shared/messages/settings";
import { planRuntimeActions } from "./planRuntimeActions";

const MINUTE = 60_000;
const settings = {
	...DEFAULT_MESSAGES_SETTINGS,
	services: DEFAULT_MESSAGES_SETTINGS.services.map((service) => ({
		...service,
		enabled: service.id !== "googlechat",
		mode: service.id === "telegram" ? ("manual" as const) : service.mode,
	})),
};

describe("planRuntimeActions", () => {
	test("loads saver services at start and leaves manual ones asleep", () => {
		expect(
			planRuntimeActions({
				settings,
				instances: {},
				loadedKeys: new Set(),
				shownKey: null,
				now: 100 * MINUTE,
			}),
		).toEqual([{ key: "whatsapp-1", action: "load" }]);
	});

	test("loads the shown service and puts an idle one to sleep", () => {
		expect(
			planRuntimeActions({
				settings,
				instances: {
					"whatsapp-1": { ...EMPTY_MESSAGES_RUNTIME, activeSince: 90 * MINUTE },
				},
				loadedKeys: new Set(["whatsapp-1", "googlechat-1"]),
				shownKey: "telegram-1",
				now: 100 * MINUTE,
			}),
		).toEqual([
			{ key: "whatsapp-1", action: "sleep" },
			{ key: "telegram-1", action: "load" },
			{ key: "googlechat-1", action: "sleep" },
		]);
	});

	test("unloads an account that is no longer in the settings", () => {
		expect(
			planRuntimeActions({
				settings,
				instances: {},
				loadedKeys: new Set(["whatsapp-1", "whatsapp-3"]),
				shownKey: null,
				now: 100 * MINUTE,
			}),
		).toEqual([{ key: "whatsapp-3", action: "sleep" }]);
	});

	test("wakes a sleeping service whose badge shows unread when the user comes back", () => {
		const asleep = {
			...EMPTY_MESSAGES_RUNTIME,
			sleptAt: 98 * MINUTE,
			badge: { direct: 2, indirect: 0 },
		};
		const plan = (returnedAt: number | null, badge = asleep.badge) =>
			planRuntimeActions({
				settings,
				instances: { "whatsapp-1": { ...asleep, badge } },
				loadedKeys: new Set(),
				shownKey: null,
				now: 100 * MINUTE,
				returnedAt,
			});
		expect(plan(null)).toEqual([]);
		expect(plan(99 * MINUTE)).toEqual([{ key: "whatsapp-1", action: "load" }]);
		expect(plan(99 * MINUTE, { direct: 0, indirect: 0 })).toEqual([]);
	});

	test("counts only the unread the badge shows", () => {
		const mutedOnly = {
			...EMPTY_MESSAGES_RUNTIME,
			sleptAt: 94 * MINUTE,
			badge: { direct: 0, indirect: 4 },
		};
		expect(
			planRuntimeActions({
				settings: { ...settings, badgeScope: "direct" },
				instances: { "whatsapp-1": mutedOnly },
				loadedKeys: new Set(),
				shownKey: null,
				now: 100 * MINUTE,
				returnedAt: 99 * MINUTE,
			}),
		).toEqual([]);
	});
});
