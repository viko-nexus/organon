import type { MailFolderRole } from "./folders";

export interface MailAddress {
	name: string;
	address: string;
}

export interface MailFolder {
	path: string;
	name: string;
	role: MailFolderRole | null;
}

/** One row of a message list. */
export interface MailSummary {
	accountId: string;
	folder: string;
	uid: number;
	from: MailAddress | null;
	subject: string;
	date: string | null;
	seen: boolean;
	flagged: boolean;
}

export interface MailAttachmentInfo {
	index: number;
	filename: string;
	contentType: string;
	size: number;
}

export interface MailMessage extends MailSummary {
	to: MailAddress[];
	cc: MailAddress[];
	replyTo: MailAddress[];
	messageId: string | null;
	references: string[];
	html: string | null;
	text: string;
	attachments: MailAttachmentInfo[];
}

export type MailEvent =
	| { type: "settings" }
	| { type: "unread"; total: number; byAccount: Record<string, number> }
	| { type: "changed"; accountId: string; folder: string }
	| { type: "open"; accountId: string; folder: string; uid: number }
	| { type: "status"; accountId: string; error: string | null };
