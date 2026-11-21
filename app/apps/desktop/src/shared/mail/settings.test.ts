import { describe, expect, test } from "bun:test";
import { DEFAULT_MAIL_SETTINGS, normalizeMailSettings } from "./settings";

const account = {
	id: "a1",
	email: "me@vikonexus.com",
	name: "Me",
	provider: "hostinger",
	username: "me@vikonexus.com",
	imap: { host: "imap.hostinger.com", port: 993, secure: true },
	smtp: { host: "smtp.hostinger.com", port: 465, secure: true },
};

describe("normalizeMailSettings", () => {
	test("defaults: no accounts, notifications on, remote images off", () => {
		expect(normalizeMailSettings(undefined)).toEqual(DEFAULT_MAIL_SETTINGS);
		expect(DEFAULT_MAIL_SETTINGS).toMatchObject({
			accounts: [],
			showInSidebar: true,
			notifications: true,
			sound: true,
			showPreview: true,
			loadRemoteImages: false,
		});
	});

	test("keeps valid accounts and drops broken or duplicate ones", () => {
		const result = normalizeMailSettings({
			accounts: [
				account,
				{ ...account },
				{ ...account, id: "a2", email: "not-an-email" },
				{ ...account, id: "a3", imap: { host: "", port: 993, secure: true } },
				{
					...account,
					id: "a4",
					smtp: { host: "smtp.x.com", port: 70000, secure: true },
				},
			],
		});
		expect(result.accounts.map((a) => a.id)).toEqual(["a1"]);
		expect(result.accounts[0]).toMatchObject({ provider: "hostinger" });
	});

	test("treats an unknown provider as custom", () => {
		const result = normalizeMailSettings({
			accounts: [{ ...account, provider: "aol" }],
		});
		expect(result.accounts[0]?.provider).toBe("custom");
	});
});
