import type { MailAddress, MailMessage, MailSummary } from "shared/mail/types";

interface EnvelopeAddress {
	name?: string;
	address?: string;
}

export interface FetchedMessage {
	uid: number;
	flags?: Set<string>;
	internalDate?: Date | string;
	envelope?: {
		subject?: string;
		date?: Date | string;
		from?: EnvelopeAddress[];
	};
}

const toAddress = (value: EnvelopeAddress | undefined): MailAddress | null =>
	value?.address ? { name: value.name ?? "", address: value.address } : null;

const toIso = (value: Date | string | undefined): string | null => {
	if (!value) return null;
	const date = value instanceof Date ? value : new Date(value);
	return Number.isNaN(date.getTime()) ? null : date.toISOString();
};

export function toMailSummary(
	accountId: string,
	folder: string,
	message: FetchedMessage,
): MailSummary {
	return {
		accountId,
		folder,
		uid: message.uid,
		from: toAddress(message.envelope?.from?.[0]),
		subject: message.envelope?.subject ?? "",
		date: toIso(message.envelope?.date ?? message.internalDate),
		seen: message.flags?.has("\\Seen") ?? false,
		flagged: message.flags?.has("\\Flagged") ?? false,
	};
}

interface ParsedAddressObject {
	value: EnvelopeAddress[];
}

export interface ParsedMail {
	subject?: string;
	date?: Date;
	from?: ParsedAddressObject;
	to?: ParsedAddressObject | ParsedAddressObject[];
	cc?: ParsedAddressObject | ParsedAddressObject[];
	replyTo?: ParsedAddressObject;
	messageId?: string;
	references?: string | string[];
	html?: string | false;
	text?: string;
	attachments?: {
		filename?: string;
		contentType: string;
		size: number;
		related?: boolean;
	}[];
}

const addressList = (
	value: ParsedAddressObject | ParsedAddressObject[] | undefined,
): MailAddress[] =>
	(Array.isArray(value) ? value : value ? [value] : [])
		.flatMap((item) => item.value)
		.map(toAddress)
		.filter((item): item is MailAddress => item !== null);

/** Inline images are already in the HTML, so only real attachments are listed. */
export function toMailMessage(
	summary: Pick<
		MailSummary,
		"accountId" | "folder" | "uid" | "seen" | "flagged"
	>,
	parsed: ParsedMail,
): MailMessage {
	const references = parsed.references
		? Array.isArray(parsed.references)
			? parsed.references
			: parsed.references.split(/\s+/).filter(Boolean)
		: [];
	return {
		...summary,
		from: addressList(parsed.from)[0] ?? null,
		subject: parsed.subject ?? "",
		date: toIso(parsed.date),
		to: addressList(parsed.to),
		cc: addressList(parsed.cc),
		replyTo: addressList(parsed.replyTo),
		messageId: parsed.messageId ?? null,
		references,
		html: parsed.html || null,
		text: parsed.text ?? "",
		attachments: (parsed.attachments ?? []).flatMap((attachment, index) =>
			attachment.related
				? []
				: [
						{
							index,
							filename: attachment.filename || `attachment-${index + 1}`,
							contentType: attachment.contentType,
							size: attachment.size,
						},
					],
		),
	};
}
