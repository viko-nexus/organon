import { describe, expect, test } from "bun:test";
import {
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
