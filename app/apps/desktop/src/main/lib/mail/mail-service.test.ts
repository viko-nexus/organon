import {
	afterAll,
	beforeAll,
	beforeEach,
	describe,
	expect,
	spyOn,
	test,
} from "bun:test";
import { EventEmitter } from "node:events";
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

/** A watcher's client: connects, or fails the way imapflow does (closes, then rejects). */
function watchedImap(fails: "connect" | "search" | null) {
	const emitter = new EventEmitter();
	let closed = false;
	const close = () => {
		if (closed) return;
		closed = true;
		emitter.emit("close");
	};
	const fake = {
		logouts: 0,
		on: (event: string, listener: () => void) => {
			emitter.on(event, listener);
			return fake;
		},
		connect: async () => {
			if (fails === "connect") {
				close();
				throw new Error("Connection not available");
			}
		},
		mailboxOpen: async () => ({ uidNext: 1 }),
		search: async () => {
			if (fails === "search") throw new Error("Command failed");
			return [];
		},
		logout: async () => {
			fake.logouts++;
			close();
		},
		dropConnection: close,
	};
	return fake;
}

describe("inbox watcher reconnects", () => {
	const retries: (() => void)[] = [];
	let timers: ReturnType<typeof spyOn> | null = null;
	beforeAll(() => {
		timers = spyOn(globalThis, "setTimeout").mockImplementation(((
			run: () => void,
		) => {
			retries.push(run);
			return 0 as unknown as ReturnType<typeof setTimeout>;
		}) as unknown as typeof setTimeout);
	});
	beforeEach(() => {
		retries.length = 0;
	});
	afterAll(() => {
		timers?.mockRestore();
	});

	const settle = () => new Promise((resolve) => setImmediate(resolve));

	function watching(fails: ("connect" | "search" | null)[]) {
		const clients: ReturnType<typeof watchedImap>[] = [];
		const mail = createMailService({
			getAccounts: () => [account],
			getPassword: async () => "secret",
			onNewMail: () => {},
			downloadsDir: () => "/tmp",
			createClient: () => {
				const client = watchedImap(fails[clients.length] ?? null);
				clients.push(client);
				return client as unknown as ImapFlow;
			},
		});
		mail.sync();
		return { mail, clients };
	}

	test("a connection that fails schedules one retry, not one per signal", async () => {
		const { mail, clients } = watching(["connect", "connect"]);
		await settle();
		expect(retries).toHaveLength(1);
		retries.shift()?.();
		await settle();
		expect(clients).toHaveLength(2);
		expect(retries).toHaveLength(1);
		mail.stopAll();
	});

	test("a client that fails after it connected is logged out and retried once", async () => {
		const { mail, clients } = watching(["search"]);
		await settle();
		expect(clients[0]?.logouts).toBe(1);
		expect(retries).toHaveLength(1);
		mail.stopAll();
	});

	test("a live connection that drops is retried once", async () => {
		const { mail, clients } = watching([null]);
		await settle();
		expect(retries).toHaveLength(0);
		clients[0]?.dropConnection();
		expect(retries).toHaveLength(1);
		mail.stopAll();
	});
});
