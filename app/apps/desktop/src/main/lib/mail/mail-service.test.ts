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

type WatchedMode =
	| "close-then-reject"
	| "reject-then-close"
	| "search-fails"
	| "close-after-select"
	| "held-select"
	| null;

/** A watcher's client, failing in the orders imapflow 2.11 uses. */
function watchedImap(mode: WatchedMode) {
	const emitter = new EventEmitter();
	let finishSelect = () => {};
	const close = () => {
		if (!fake.usable && fake.closed) return;
		fake.usable = false;
		fake.closed = true;
		emitter.emit("close");
	};
	const fake = {
		usable: false,
		closed: false,
		logouts: 0,
		on: (event: string, listener: () => void) => {
			emitter.on(event, listener);
			return fake;
		},
		emit: (event: string) => emitter.emit(event),
		connect: async () => {
			if (mode === "close-then-reject") {
				close();
				throw new Error("Connection not available");
			}
			if (mode === "reject-then-close") {
				setImmediate(close);
				throw new Error("Connection not available");
			}
			fake.usable = true;
		},
		mailboxOpen: () => {
			const opened = new Promise<{ uidNext: number }>((resolve) => {
				finishSelect = () => resolve({ uidNext: 1 });
			});
			if (mode !== "held-select") finishSelect();
			if (mode === "close-after-select") close();
			return opened;
		},
		search: async () => {
			if (fake.closed) return undefined;
			if (mode === "search-fails") throw new Error("Command failed");
			return [1, 2];
		},
		logout: async () => {
			fake.logouts++;
			close();
		},
		dropConnection: close,
		finishSelect: () => finishSelect(),
	};
	return fake;
}

describe("inbox watcher reconnects", () => {
	const timers: (() => void)[] = [];
	let spy: ReturnType<typeof spyOn> | null = null;
	beforeAll(() => {
		spy = spyOn(globalThis, "setTimeout").mockImplementation(((
			run: () => void,
		) => {
			timers.push(run);
			return 0 as unknown as ReturnType<typeof setTimeout>;
		}) as unknown as typeof setTimeout);
	});
	beforeEach(() => {
		timers.length = 0;
	});
	afterAll(() => {
		spy?.mockRestore();
	});

	const settle = () => new Promise((resolve) => setImmediate(resolve));

	function watching(modes: WatchedMode[]) {
		const clients: ReturnType<typeof watchedImap>[] = [];
		const mail = createMailService({
			getAccounts: () => [account],
			getPassword: async () => "secret",
			onNewMail: () => {},
			downloadsDir: () => "/tmp",
			createClient: () => {
				const client = watchedImap(modes[clients.length] ?? null);
				clients.push(client);
				return client as unknown as ImapFlow;
			},
		});
		mail.sync();
		return { mail, clients };
	}

	for (const order of ["close-then-reject", "reject-then-close"] as const) {
		test(`a failed connection (${order}) schedules one retry, not one per signal`, async () => {
			const { mail, clients } = watching([order, order]);
			await settle();
			await settle();
			expect(timers).toHaveLength(1);
			timers.shift()?.();
			await settle();
			await settle();
			expect(clients).toHaveLength(2);
			expect(timers).toHaveLength(1);
			mail.stopAll();
		});
	}

	test("a client that fails after it connected is logged out and retried once", async () => {
		const { mail, clients } = watching(["search-fails"]);
		await settle();
		expect(clients[0]?.logouts).toBe(1);
		expect(timers).toHaveLength(1);
		mail.stopAll();
	});

	test("a live connection that drops is retried once", async () => {
		const { mail, clients } = watching([null]);
		await settle();
		expect(timers).toHaveLength(0);
		clients[0]?.dropConnection();
		expect(timers).toHaveLength(1);
		mail.stopAll();
	});

	test("a connection that closes right after SELECT is retried", async () => {
		const { mail } = watching(["close-after-select"]);
		await settle();
		expect(timers).toHaveLength(1);
		mail.stopAll();
	});

	test("stopping while SELECT runs closes that client and keeps no count", async () => {
		const { mail, clients } = watching(["held-select"]);
		await settle();
		mail.stopAll();
		clients[0]?.finishSelect();
		await settle();
		expect(clients[0]?.logouts).toBe(1);
		expect(mail.unread()).toEqual({ total: 0, byAccount: {} });
		expect(timers).toHaveLength(0);
	});

	test("a count from a client that dropped does not reset the badge", async () => {
		const { mail, clients } = watching([null]);
		await settle();
		expect(mail.unread().byAccount).toEqual({ a1: 2 });
		clients[0]?.emit("flags");
		clients[0]?.dropConnection();
		timers.shift()?.();
		await settle();
		expect(mail.unread().byAccount).toEqual({ a1: 2 });
		mail.stopAll();
	});
});
