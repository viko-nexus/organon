import { resolveMx } from "node:dns/promises";
import {
	detectProviderByDomain,
	detectProviderByMx,
	MAIL_PROVIDERS,
	type MailProvider,
} from "shared/mail/providers";

/** Finds the provider from the address, or from the domain's MX records. */
export async function detectMailProvider(
	email: string,
	lookupMx: (domain: string) => Promise<{ exchange: string }[]> = resolveMx,
): Promise<MailProvider | null> {
	const domain = email.split("@")[1]?.trim().toLowerCase();
	if (!domain) return null;
	const byDomain = detectProviderByDomain(domain);
	if (byDomain) return MAIL_PROVIDERS[byDomain];
	try {
		const records = await lookupMx(domain);
		const byMx = detectProviderByMx(records.map((record) => record.exchange));
		return byMx ? MAIL_PROVIDERS[byMx] : null;
	} catch {
		return null;
	}
}
