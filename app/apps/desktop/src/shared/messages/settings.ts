import {
	isMessagesServiceId,
	MESSAGES_MAX_ACCOUNTS,
	MESSAGES_SERVICE_IDS,
	MESSAGES_SERVICES,
	type MessagesInstanceKey,
	type MessagesServiceId,
	messagesInstanceKey,
} from "./catalog";

/** saver: sleeps when unused and wakes on an interval. */
export type MessagesMode = "saver" | "always" | "manual";
export const MESSAGES_MODES: readonly MessagesMode[] = [
	"saver",
	"always",
	"manual",
];

/** direct: chats with one person. all: groups and spaces as well. */
export type MessagesBadgeScope = "direct" | "all";

export interface MessagesServiceSettings {
	id: MessagesServiceId;
	account: number;
	enabled: boolean;
	name: string | null;
	mode: MessagesMode;
	notifications: boolean;
	sound: boolean;
	showPreview: boolean;
}

export interface MessagesSettings {
	showInSidebar: boolean;
	badgeScope: MessagesBadgeScope;
	sleepAfterMinutes: number;
	wakeEveryMinutes: number;
	/** Clean an account's cache when it wakes with more than this; null is off. */
	autoCleanCacheMb: number | null;
	/** In the order of the service strip. */
	services: MessagesServiceSettings[];
}

export const MESSAGES_MINUTES_RANGE = { min: 1, max: 1440 } as const;
export const MESSAGES_AUTO_CLEAN_RANGE = { min: 100, max: 100_000 } as const;

function defaultService(id: MessagesServiceId): MessagesServiceSettings {
	return {
		id,
		account: 1,
		enabled: false,
		name: null,
		mode: "saver",
		notifications: true,
		sound: true,
		showPreview: true,
	};
}

export const DEFAULT_MESSAGES_SETTINGS: MessagesSettings = Object.freeze({
	showInSidebar: true,
	badgeScope: "direct",
	sleepAfterMinutes: 5,
	wakeEveryMinutes: 15,
	autoCleanCacheMb: 500,
	services: MESSAGES_SERVICE_IDS.map(defaultService),
}) as MessagesSettings;

export function serviceKey(
	service: MessagesServiceSettings,
): MessagesInstanceKey {
	return messagesInstanceKey(service.id, service.account);
}

export function serviceDisplayName(service: MessagesServiceSettings): string {
	if (service.name) return service.name;
	const name = MESSAGES_SERVICES[service.id].name;
	return service.account > 1 ? `${name} ${service.account}` : name;
}

const isRecord = (value: unknown): value is Record<string, unknown> =>
	typeof value === "object" && value !== null && !Array.isArray(value);

const bool = (value: unknown, fallback: boolean): boolean =>
	typeof value === "boolean" ? value : fallback;

function minutes(value: unknown, fallback: number): number {
	if (typeof value !== "number" || !Number.isFinite(value)) return fallback;
	return Math.min(
		MESSAGES_MINUTES_RANGE.max,
		Math.max(MESSAGES_MINUTES_RANGE.min, Math.round(value)),
	);
}

function autoCleanCacheMb(value: unknown): number | null {
	if (value === null) return null;
	if (typeof value !== "number" || !Number.isFinite(value)) {
		return DEFAULT_MESSAGES_SETTINGS.autoCleanCacheMb;
	}
	return Math.min(
		MESSAGES_AUTO_CLEAN_RANGE.max,
		Math.max(MESSAGES_AUTO_CLEAN_RANGE.min, Math.round(value)),
	);
}

function normalizeAccount(value: unknown): number | null {
	if (value === undefined) return 1;
	return typeof value === "number" &&
		Number.isInteger(value) &&
		value >= 1 &&
		value <= MESSAGES_MAX_ACCOUNTS
		? value
		: null;
}

function normalizeService(
	raw: Record<string, unknown>,
): MessagesServiceSettings | null {
	if (!isMessagesServiceId(raw.id)) return null;
	const account = normalizeAccount(raw.account);
	if (account === null) return null;
	const fallback = defaultService(raw.id);
	const name = typeof raw.name === "string" ? raw.name.trim() : "";
	return {
		id: raw.id,
		account,
		enabled: bool(raw.enabled, fallback.enabled),
		name: name.length > 0 ? name.slice(0, 60) : null,
		mode: MESSAGES_MODES.includes(raw.mode as MessagesMode)
			? (raw.mode as MessagesMode)
			: fallback.mode,
		notifications: bool(raw.notifications, fallback.notifications),
		sound: bool(raw.sound, fallback.sound),
		showPreview: bool(raw.showPreview, fallback.showPreview),
	};
}

/** Accepts whatever app-state.json holds and returns complete settings. */
export function normalizeMessagesSettings(raw: unknown): MessagesSettings {
	if (!isRecord(raw)) return DEFAULT_MESSAGES_SETTINGS;
	const defaults = DEFAULT_MESSAGES_SETTINGS;
	const services: MessagesServiceSettings[] = [];
	const seen = new Set<string>();
	for (const entry of Array.isArray(raw.services) ? raw.services : []) {
		if (!isRecord(entry)) continue;
		const service = normalizeService(entry);
		if (!service || seen.has(serviceKey(service))) continue;
		seen.add(serviceKey(service));
		services.push(service);
	}
	for (const service of defaults.services) {
		if (!seen.has(serviceKey(service))) services.push(service);
	}
	return {
		showInSidebar: bool(raw.showInSidebar, defaults.showInSidebar),
		badgeScope:
			raw.badgeScope === "all" || raw.badgeScope === "direct"
				? raw.badgeScope
				: defaults.badgeScope,
		sleepAfterMinutes: minutes(
			raw.sleepAfterMinutes,
			defaults.sleepAfterMinutes,
		),
		wakeEveryMinutes: minutes(raw.wakeEveryMinutes, defaults.wakeEveryMinutes),
		autoCleanCacheMb: autoCleanCacheMb(raw.autoCleanCacheMb),
		services,
	};
}

export function moveMessagesService(
	settings: MessagesSettings,
	fromKey: MessagesInstanceKey,
	toKey: MessagesInstanceKey,
): MessagesSettings {
	const from = settings.services.findIndex((s) => serviceKey(s) === fromKey);
	const to = settings.services.findIndex((s) => serviceKey(s) === toKey);
	if (from < 0 || to < 0 || from === to) return settings;
	const services = [...settings.services];
	const [moved] = services.splice(from, 1);
	if (moved) services.splice(to, 0, moved);
	return { ...settings, services };
}

/**
 * Turns on the first switched-off account of a service, or adds the next
 * account after its last one. Null when the service has no room left.
 */
export function addMessagesAccount(
	settings: MessagesSettings,
	id: MessagesServiceId,
): { settings: MessagesSettings; key: MessagesInstanceKey } | null {
	const accounts = settings.services
		.filter((service) => service.id === id)
		.sort((a, b) => a.account - b.account);
	const switchedOff = accounts.find((service) => !service.enabled);
	if (switchedOff) {
		return {
			key: serviceKey(switchedOff),
			settings: {
				...settings,
				services: settings.services.map((service) =>
					service === switchedOff ? { ...service, enabled: true } : service,
				),
			},
		};
	}
	const used = new Set(accounts.map((service) => service.account));
	let account = 1;
	while (used.has(account)) account += 1;
	if (account > MESSAGES_MAX_ACCOUNTS) return null;
	const added = { ...defaultService(id), account, enabled: true };
	const services = [...settings.services];
	const lastIndex = services.findLastIndex((service) => service.id === id);
	services.splice(lastIndex === -1 ? services.length : lastIndex + 1, 0, added);
	return { key: serviceKey(added), settings: { ...settings, services } };
}

/** Removes an extra account; the first account of a service is only switched off. */
export function removeMessagesAccount(
	settings: MessagesSettings,
	key: MessagesInstanceKey,
): MessagesSettings {
	return {
		...settings,
		services: settings.services.flatMap((service) => {
			if (serviceKey(service) !== key) return [service];
			return service.account === 1 ? [{ ...service, enabled: false }] : [];
		}),
	};
}

/** What adding an account of this service would do. */
export function nextAccountSlot(
	services: MessagesServiceSettings[],
	id: MessagesServiceId,
): "first" | "another" | "full" {
	const accounts = services.filter((service) => service.id === id);
	const first = accounts.find((service) => service.account === 1);
	if (!first || !first.enabled) return "first";
	if (accounts.some((service) => !service.enabled)) return "another";
	return accounts.length < MESSAGES_MAX_ACCOUNTS ? "another" : "full";
}
