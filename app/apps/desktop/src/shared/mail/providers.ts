export const MAIL_PROVIDER_IDS = [
	"gmail",
	"yahoo",
	"hostinger",
	"titan",
	"custom",
] as const;
export type MailProviderId = (typeof MAIL_PROVIDER_IDS)[number];

export interface MailServer {
	host: string;
	port: number;
	/** TLS from the start (993, 465); false means STARTTLS. */
	secure: boolean;
}

export interface MailProvider {
	id: Exclude<MailProviderId, "custom">;
	name: string;
	imap: MailServer;
	smtp: MailServer;
	/** The account password is refused; an app password is needed. */
	needsAppPassword: boolean;
	/** How to make an app password, from the provider's help. */
	helpUrl: string;
	/** Length of an app password, only where the provider's help states it. */
	appPasswordLength?: number;
	/** The provider files sent mail itself, so the app must not add a copy. */
	savesSentCopy: boolean;
}

export const MAIL_PROVIDERS: Record<
	Exclude<MailProviderId, "custom">,
	MailProvider
> = {
	gmail: {
		id: "gmail",
		name: "Gmail",
		imap: { host: "imap.gmail.com", port: 993, secure: true },
		smtp: { host: "smtp.gmail.com", port: 465, secure: true },
		needsAppPassword: true,
		helpUrl: "https://support.google.com/mail/answer/185833",
		// "An app password is a 16-digit passcode" (support.google.com/accounts/answer/185833).
		appPasswordLength: 16,
		savesSentCopy: true,
	},
	yahoo: {
		id: "yahoo",
		name: "Yahoo Mail",
		imap: { host: "imap.mail.yahoo.com", port: 993, secure: true },
		smtp: { host: "smtp.mail.yahoo.com", port: 465, secure: true },
		needsAppPassword: true,
		helpUrl: "https://help.yahoo.com/kb/SLN15241.html",
		savesSentCopy: false,
	},
	hostinger: {
		id: "hostinger",
		name: "Hostinger Email",
		imap: { host: "imap.hostinger.com", port: 993, secure: true },
		smtp: { host: "smtp.hostinger.com", port: 465, secure: true },
		needsAppPassword: false,
		helpUrl:
			"https://support.hostinger.com/en/articles/1575756-how-to-get-email-account-configuration-details-for-hostinger-email",
		savesSentCopy: false,
	},
	titan: {
		id: "titan",
		name: "Titan Email",
		imap: { host: "imap.titan.email", port: 993, secure: true },
		smtp: { host: "smtp.titan.email", port: 465, secure: true },
		needsAppPassword: false,
		helpUrl:
			"https://support.hostinger.com/en/articles/5966022-how-to-get-email-account-configuration-details-for-titan-email",
		savesSentCopy: false,
	},
};

const DOMAINS: Record<string, MailProvider["id"]> = {
	"gmail.com": "gmail",
	"googlemail.com": "gmail",
	"yahoo.com": "yahoo",
	"yahoo.co.id": "yahoo",
	"ymail.com": "yahoo",
	"rocketmail.com": "yahoo",
};

export function detectProviderByDomain(
	domain: string,
): MailProvider["id"] | null {
	return DOMAINS[domain.trim().toLowerCase()] ?? null;
}

const MX_SUFFIXES: [string, MailProvider["id"]][] = [
	[".google.com", "gmail"],
	[".googlemail.com", "gmail"],
	[".hostinger.com", "hostinger"],
	[".titan.email", "titan"],
	[".yahoodns.net", "yahoo"],
];

/** A custom domain's mail host, from its MX records. */
export function detectProviderByMx(
	mxHosts: string[],
): MailProvider["id"] | null {
	for (const host of mxHosts) {
		const name = host.trim().toLowerCase().replace(/\.$/, "");
		for (const [suffix, provider] of MX_SUFFIXES) {
			if (name.endsWith(suffix)) return provider;
		}
	}
	return null;
}

/**
 * A copied app password can keep the spaces it is shown with, which the
 * servers refuse. Other passwords may contain spaces, so they stay as typed.
 */
export function cleanMailPassword(
	provider: MailProviderId,
	password: string,
): string {
	return provider !== "custom" && MAIL_PROVIDERS[provider].needsAppPassword
		? password.replace(/\s+/g, "")
		: password;
}
