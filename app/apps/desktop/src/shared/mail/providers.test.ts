import { describe, expect, test } from "bun:test";
import {
	cleanMailPassword,
	detectProviderByDomain,
	detectProviderByMx,
	MAIL_PROVIDERS,
} from "./providers";

describe("mail providers", () => {
	test("knows the servers of Gmail, Yahoo and Hostinger", () => {
		expect(MAIL_PROVIDERS.gmail.imap).toEqual({
			host: "imap.gmail.com",
			port: 993,
			secure: true,
		});
		expect(MAIL_PROVIDERS.yahoo.smtp.host).toBe("smtp.mail.yahoo.com");
		expect(MAIL_PROVIDERS.hostinger.imap.host).toBe("imap.hostinger.com");
		expect(MAIL_PROVIDERS.gmail.needsAppPassword).toBe(true);
		expect(MAIL_PROVIDERS.hostinger.needsAppPassword).toBe(false);
	});

	test("states an app password's length only where the provider documents it", () => {
		expect(MAIL_PROVIDERS.gmail.appPasswordLength).toBe(16);
		expect(MAIL_PROVIDERS.yahoo.appPasswordLength).toBeUndefined();
	});

	test("finds the provider from a public mail domain", () => {
		expect(detectProviderByDomain("Gmail.com")).toBe("gmail");
		expect(detectProviderByDomain("googlemail.com")).toBe("gmail");
		expect(detectProviderByDomain("yahoo.co.id")).toBe("yahoo");
		expect(detectProviderByDomain("ymail.com")).toBe("yahoo");
		expect(detectProviderByDomain("vikonexus.com")).toBeNull();
	});

	test("finds the provider of a custom domain from its MX hosts", () => {
		expect(detectProviderByMx(["mx1.hostinger.com", "mx2.hostinger.com"])).toBe(
			"hostinger",
		);
		expect(detectProviderByMx(["aspmx.l.google.com"])).toBe("gmail");
		expect(detectProviderByMx(["mx1.titan.email"])).toBe("titan");
		expect(detectProviderByMx(["mx.example.net"])).toBeNull();
		expect(detectProviderByMx(["notgoogle.com.evil"])).toBeNull();
	});
});

describe("cleanMailPassword", () => {
	test("drops the spaces Google and Yahoo show inside app passwords", () => {
		expect(cleanMailPassword("gmail", " abcd efgh ijkl mnop \n")).toBe(
			"abcdefghijklmnop",
		);
		expect(cleanMailPassword("yahoo", "abcd efgh ijkl mnop")).toBe(
			"abcdefghijklmnop",
		);
	});

	test("keeps other passwords exactly as typed, spaces included", () => {
		expect(cleanMailPassword("hostinger", " my pass ")).toBe(" my pass ");
		expect(cleanMailPassword("custom", "a b")).toBe("a b");
	});
});
