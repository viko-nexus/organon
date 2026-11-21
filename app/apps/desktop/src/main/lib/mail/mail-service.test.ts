import { describe, expect, test } from "bun:test";
import type { ImapFlow } from "imapflow";
import type { MailAccount, MailEvent } from "shared/mail";
import { createMailService } from "./mail-service";

interface FakeMessage {
	uid: number;
	seen: boolean;
}

/** Enough of ImapFlow for the command connection: one mailbox at a time. */
function fakeImap(mailboxes: Record<string, FakeMessage[]>) {
	let selected = "INBOX";
	const fake = {
		on: () => fake,
		connect: async () => {},
		logout: async () => {},
		list: async () => [
			{ path: "INBOX", name: "INBOX", flags: new Set(), specialUse: "\\Inbox" },
			{ path: "Trash", name: "Trash", flags: new Set(), specialUse: "\\Trash" },
		],
		getMailboxLock: async (folder: string) => {
			selected = folder;
			return { release: () => {} };
		},
		search: async (query: { seen?: boolean }) =>
			(mailboxes[selected] ?? [])
				.filter(
					(message) => query.seen === undefined || message.seen === query.seen,
				)
				.map((message) => message.uid),
		messageFlagsAdd: async (range: string) => {
			for (const message of mailboxes[selected] ?? []) {
				if (range.split(",").includes(String(message.uid))) message.seen = true;
			}
			return true;
		},
		messageMove: async (range: string, to: string) => {
			const uids = range.split(",");
			const moving = (mailboxes[selected] ?? []).filter((message) =>
				uids.includes(String(message.uid)),
			);
			mailboxes[selected] = (mailboxes[selected] ?? []).filter(
				(message) => !moving.includes(message),
			);
			mailboxes[to] = [...(mailboxes[to] ?? []), ...moving];
			return true;
		},
	};
	return fake as unknown as ImapFlow;
}

const account = {
	id: "a1",
	email: "me@example.com",
	name: "Me",
	provider: "custom",
	username: "me@example.com",
	imap: { host: "imap.example.com", port: 993, secure: true },
	smtp: { host: "smtp.example.com", port: 465, secure: true },
} satisfies MailAccount;

function service(mailboxes: Record<string, FakeMessage[]>) {
	const events: MailEvent[] = [];
	const mail = createMailService({
		getAccounts: () => [account],
		getPassword: async () => "secret",
		onNewMail: () => {},
		downloadsDir: () => "/tmp",
		createClient: () => fakeImap(mailboxes),
	});
	mail.onEvent((event) => events.push(event));
	const lastUnread = () =>
		events.filter((event) => event.type === "unread").at(-1);
	return { mail, lastUnread };
}

describe("unread count after Organon's own changes", () => {
	test("deleting an unread mail lowers the count without waiting for the server", async () => {
		const { mail, lastUnread } = service({
			INBOX: [
				{ uid: 1, seen: false },
				{ uid: 2, seen: false },
			],
		});
		await mail.move("a1", "INBOX", [1], "trash");
		expect(lastUnread()).toEqual({
			type: "unread",
			total: 1,
			byAccount: { a1: 1 },
		});
		expect(mail.unread()).toEqual({ total: 1, byAccount: { a1: 1 } });
	});

	test("marking a mail read lowers the count", async () => {
		const { mail, lastUnread } = service({
			INBOX: [
				{ uid: 1, seen: false },
				{ uid: 2, seen: false },
			],
		});
		await mail.setSeen("a1", "INBOX", [2], true);
		expect(lastUnread()).toEqual({
			type: "unread",
			total: 1,
			byAccount: { a1: 1 },
		});
	});
});
