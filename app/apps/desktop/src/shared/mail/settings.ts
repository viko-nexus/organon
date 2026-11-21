import {
	MAIL_PROVIDER_IDS,
	type MailProviderId,
	type MailServer,
} from "./providers";

export interface MailAccount {
	id: string;
	email: string;
	/** Shown as the sender name. */
	name: string;
	provider: MailProviderId;
	username: string;
	imap: MailServer;
	smtp: MailServer;
}

export interface MailSettings {
	accounts: MailAccount[];
	showInSidebar: boolean;
	notifications: boolean;
	sound: boolean;
	/** Show sender and subject in notifications. */
	showPreview: boolean;
	/** Load images from the internet in emails without asking. */
	loadRemoteImages: boolean;
}

export const DEFAULT_MAIL_SETTINGS: MailSettings = Object.freeze({
	accounts: [],
	showInSidebar: true,
	notifications: true,
	sound: true,
	showPreview: true,
	loadRemoteImages: false,
}) as MailSettings;

const EMAIL = /^[^\s@]+@[^\s@]+\.[^\s@]+$/;

const isRecord = (value: unknown): value is Record<string, unknown> =>
	typeof value === "object" && value !== null && !Array.isArray(value);

const bool = (value: unknown, fallback: boolean): boolean =>
	typeof value === "boolean" ? value : fallback;

const text = (value: unknown, max = 320): string =>
	typeof value === "string" ? value.trim().slice(0, max) : "";

export function isEmailAddress(value: string): boolean {
	return EMAIL.test(value);
}

function normalizeServer(raw: unknown): MailServer | null {
	if (!isRecord(raw)) return null;
	const host = text(raw.host, 253);
	const port = raw.port;
	if (!host || /\s/.test(host)) return null;
	if (
		typeof port !== "number" ||
		!Number.isInteger(port) ||
		port < 1 ||
		port > 65535
	) {
		return null;
	}
	return { host, port, secure: bool(raw.secure, true) };
}

function normalizeAccount(raw: unknown): MailAccount | null {
	if (!isRecord(raw)) return null;
	const id = text(raw.id, 64);
	const email = text(raw.email).toLowerCase();
	const imap = normalizeServer(raw.imap);
	const smtp = normalizeServer(raw.smtp);
	if (!id || !isEmailAddress(email) || !imap || !smtp) return null;
	return {
		id,
		email,
		name: text(raw.name, 120),
		provider: MAIL_PROVIDER_IDS.includes(raw.provider as MailProviderId)
			? (raw.provider as MailProviderId)
			: "custom",
		username: text(raw.username) || email,
		imap,
		smtp,
	};
}

export function normalizeMailSettings(raw: unknown): MailSettings {
	if (!isRecord(raw)) return DEFAULT_MAIL_SETTINGS;
	const defaults = DEFAULT_MAIL_SETTINGS;
	const accounts: MailAccount[] = [];
	const seen = new Set<string>();
	for (const entry of Array.isArray(raw.accounts) ? raw.accounts : []) {
		const account = normalizeAccount(entry);
		if (!account || seen.has(account.id)) continue;
		seen.add(account.id);
		accounts.push(account);
	}
	return {
		accounts,
		showInSidebar: bool(raw.showInSidebar, defaults.showInSidebar),
		notifications: bool(raw.notifications, defaults.notifications),
		sound: bool(raw.sound, defaults.sound),
		showPreview: bool(raw.showPreview, defaults.showPreview),
		loadRemoteImages: bool(raw.loadRemoteImages, defaults.loadRemoteImages),
	};
}
