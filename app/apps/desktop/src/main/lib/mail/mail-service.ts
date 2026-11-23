import { EventEmitter } from "node:events";
import { existsSync } from "node:fs";
import { writeFile } from "node:fs/promises";
import path from "node:path";
import { ImapFlow } from "imapflow";
import { simpleParser } from "mailparser";
import nodemailer from "nodemailer";
import MailComposer from "nodemailer/lib/mail-composer";
import { buildQuotedBodies } from "shared/mail/compose";
import {
	archiveFolder,
	folderRole,
	sentFolder,
	trashFolder,
} from "shared/mail/folders";
import { MAIL_PROVIDERS } from "shared/mail/providers";
import type { MailAccount } from "shared/mail/settings";
import type {
	MailEvent,
	MailFolder,
	MailMessage,
	MailSummary,
} from "shared/mail/types";
import {
	type FetchedMessage,
	type ParsedMail,
	toMailMessage,
	toMailSummary,
} from "./mail-mappers";

export const MAIL_LIST_LIMIT = 50;
/** "Load more" stops here, so one list never fetches a whole mailbox. */
export const MAIL_MAX_LIST = 500;
const COMMAND_IDLE_MS = 2 * 60_000;
const RECONNECT_MIN_MS = 30_000;
const RECONNECT_MAX_MS = 5 * 60_000;
const UNREAD_DEBOUNCE_MS = 1_000;
const MAX_NOTIFIED_AT_ONCE = 3;

export class MailError extends Error {
	constructor(
		readonly kind: "auth" | "connect" | "missing",
		message: string,
	) {
		super(message);
	}
}

export interface MailServiceDeps {
	getAccounts(): MailAccount[];
	getPassword(accountId: string): Promise<string | null>;
	onNewMail(account: MailAccount, message: MailSummary, more: number): void;
	downloadsDir(): string;
	/** Opens an IMAP client; tests pass a fake. */
	createClient?: (account: MailAccount, password: string) => ImapFlow;
}

interface Watcher {
	client: ImapFlow | null;
	lastUid: number;
	retryMs: number;
	retryTimer: ReturnType<typeof setTimeout> | null;
	unreadTimer: ReturnType<typeof setTimeout> | null;
	stopped: boolean;
}

interface CommandConnection {
	client: Promise<ImapFlow>;
	queue: Promise<unknown>;
	closeTimer: ReturnType<typeof setTimeout> | null;
}

function imapClient(account: MailAccount, password: string): ImapFlow {
	return new ImapFlow({
		host: account.imap.host,
		port: account.imap.port,
		secure: account.imap.secure,
		auth: { user: account.username, pass: password },
		logger: false,
	});
}

/** imapflow says "Command failed"; the server's own text is in `response`. */
export function toMailError(error: unknown): MailError {
	if (error instanceof MailError) return error;
	const details = error as {
		authenticationFailed?: boolean;
		response?: unknown;
		responseText?: unknown;
	} | null;
	const serverText = [details?.responseText, details?.response].find(
		(value): value is string =>
			typeof value === "string" && value.trim() !== "",
	);
	const message =
		serverText?.trim() ||
		(error instanceof Error ? error.message : String(error));
	return new MailError(
		details?.authenticationFailed ? "auth" : "connect",
		message,
	);
}

export function createMailService(deps: MailServiceDeps) {
	const newClient = deps.createClient ?? imapClient;
	const events = new EventEmitter();
	const watchers = new Map<string, Watcher>();
	const commands = new Map<string, CommandConnection>();
	const unread = new Map<string, number>();
	type ParsedWithContent = ParsedMail & {
		attachments?: {
			content: Buffer;
			filename?: string;
			contentType: string;
			size: number;
			related?: boolean;
		}[];
	};
	const lastParsed = new Map<
		string,
		{ key: string; parsed: ParsedWithContent }
	>();

	const emit = (event: MailEvent) => events.emit("event", event);
	const account = (accountId: string) => {
		const found = deps.getAccounts().find((item) => item.id === accountId);
		if (!found) throw new MailError("missing", "Unknown mail account");
		return found;
	};
	const password = async (accountId: string) => {
		const value = await deps.getPassword(accountId);
		if (!value) throw new MailError("auth", "No saved password");
		return value;
	};

	const emitUnread = () => {
		const byAccount = Object.fromEntries(unread);
		const total = [...unread.values()].reduce((sum, count) => sum + count, 0);
		emit({ type: "unread", total, byAccount });
	};

	// Commands: one connection per account, opened on demand and closed when idle.
	const withClient = async <T>(
		accountId: string,
		run: (client: ImapFlow) => Promise<T>,
	): Promise<T> => {
		let connection = commands.get(accountId);
		if (!connection) {
			const target = account(accountId);
			const client = password(accountId).then(async (pass) => {
				const created = newClient(target, pass);
				created.on("error", () => {});
				created.on("close", () => {
					if (commands.get(accountId)?.client === connection?.client) {
						commands.delete(accountId);
					}
				});
				await created.connect();
				return created;
			});
			connection = { client, queue: Promise.resolve(), closeTimer: null };
			commands.set(accountId, connection);
			client.catch(() => commands.delete(accountId));
		}
		const current = connection;
		if (current.closeTimer) clearTimeout(current.closeTimer);
		const result = current.queue.then(async () => run(await current.client));
		current.queue = result.catch(() => {});
		try {
			return await result;
		} catch (error) {
			throw toMailError(error);
		} finally {
			current.closeTimer = setTimeout(() => {
				commands.delete(accountId);
				void current.client.then((client) => client.logout()).catch(() => {});
			}, COMMAND_IDLE_MS);
		}
	};

	const withMailbox = <T>(
		accountId: string,
		folder: string,
		run: (client: ImapFlow) => Promise<T>,
	) =>
		withClient(accountId, async (client) => {
			const lock = await client.getMailboxLock(folder);
			try {
				return await run(client);
			} finally {
				lock.release();
			}
		});

	// Watchers: one connection per account kept on the inbox, idling for new mail.
	const refreshUnread = async (accountId: string, client: ImapFlow) => {
		const unseen = await client.search({ seen: false }, { uid: true });
		// A closed client answers undefined; a stopped or replaced one no longer counts.
		if (!Array.isArray(unseen) || watchers.get(accountId)?.client !== client) {
			return;
		}
		unread.set(accountId, unseen.length);
		emitUnread();
	};

	/** After Organon's own change, count now instead of waiting for the server's push. */
	const recountUnread = async (accountId: string) => {
		const unseen = await withMailbox(accountId, "INBOX", (client) =>
			client.search({ seen: false }, { uid: true }),
		);
		unread.set(accountId, Array.isArray(unseen) ? unseen.length : 0);
		emitUnread();
	};

	const scheduleUnread = (accountId: string) => {
		const watcher = watchers.get(accountId);
		if (!watcher?.client) return;
		if (watcher.unreadTimer) clearTimeout(watcher.unreadTimer);
		const client = watcher.client;
		watcher.unreadTimer = setTimeout(() => {
			void refreshUnread(accountId, client).catch(() => {});
		}, UNREAD_DEBOUNCE_MS);
	};

	const announceNew = async (accountId: string, client: ImapFlow) => {
		const watcher = watchers.get(accountId);
		if (!watcher) return;
		const fetched = await client.fetchAll(
			`${watcher.lastUid + 1}:*`,
			{ uid: true, envelope: true, flags: true, internalDate: true },
			{ uid: true },
		);
		const fresh = fetched
			.filter((message) => message.uid > watcher.lastUid)
			.map((message) =>
				toMailSummary(accountId, "INBOX", message as FetchedMessage),
			)
			.filter((message) => !message.seen);
		for (const message of fetched) {
			watcher.lastUid = Math.max(watcher.lastUid, message.uid);
		}
		const target = deps.getAccounts().find((item) => item.id === accountId);
		if (target && fresh.length > 0) {
			const shown = fresh.slice(-MAX_NOTIFIED_AT_ONCE);
			for (const [index, message] of shown.entries()) {
				const more =
					index === shown.length - 1 ? fresh.length - shown.length : 0;
				deps.onNewMail(target, message, more);
			}
		}
		emit({ type: "changed", accountId, folder: "INBOX" });
	};

	const startWatcher = (accountId: string) => {
		const watcher: Watcher = {
			client: null,
			lastUid: 0,
			retryMs: RECONNECT_MIN_MS,
			retryTimer: null,
			unreadTimer: null,
			stopped: false,
		};
		watchers.set(accountId, watcher);

		// A failed attempt both closes and throws: one retry may be pending at a time, or each
		// failure doubles the connections.
		const retry = (error: string | null) => {
			if (watcher.stopped || watcher.retryTimer) return;
			emit({ type: "status", accountId, error });
			watcher.retryTimer = setTimeout(() => {
				watcher.retryTimer = null;
				void connect();
			}, watcher.retryMs);
			watcher.retryMs = Math.min(watcher.retryMs * 2, RECONNECT_MAX_MS);
		};

		const connect = async () => {
			if (watcher.stopped) return;
			let client: ImapFlow | null = null;
			try {
				const target = account(accountId);
				const pass = await password(accountId);
				if (watcher.stopped) return;
				const created = newClient(target, pass);
				client = created;
				created.on("error", () => {});
				created.on("close", () => {
					if (watcher.client !== created) return;
					watcher.client = null;
					retry(null);
				});
				await created.connect();
				if (watcher.stopped) {
					await created.logout().catch(() => {});
					return;
				}
				const mailbox = await created.mailboxOpen("INBOX");
				if (watcher.stopped) {
					await created.logout().catch(() => {});
					return;
				}
				// Closed before it became the watcher's client, so 'close' did not retry.
				if (!created.usable)
					throw new MailError("connect", "Connection closed");
				watcher.client = created;
				watcher.lastUid = Math.max(watcher.lastUid, mailbox.uidNext - 1);
				watcher.retryMs = RECONNECT_MIN_MS;
				emit({ type: "status", accountId, error: null });
				created.on("exists", () => {
					void announceNew(accountId, created).catch(() => {});
					scheduleUnread(accountId);
				});
				created.on("expunge", () => scheduleUnread(accountId));
				created.on("flags", () => scheduleUnread(accountId));
				await refreshUnread(accountId, created);
			} catch (error) {
				// The failed client is closed here, or it stays open beside the next one.
				if (client && watcher.client === client) watcher.client = null;
				void client?.logout().catch(() => {});
				retry(toMailError(error).message);
			}
		};
		void connect();
	};

	const stopWatcher = (accountId: string) => {
		const watcher = watchers.get(accountId);
		if (!watcher) return;
		watcher.stopped = true;
		if (watcher.retryTimer) clearTimeout(watcher.retryTimer);
		if (watcher.unreadTimer) clearTimeout(watcher.unreadTimer);
		void watcher.client?.logout().catch(() => {});
		watchers.delete(accountId);
		unread.delete(accountId);
		const connection = commands.get(accountId);
		commands.delete(accountId);
		void connection?.client.then((client) => client.logout()).catch(() => {});
		emitUnread();
	};

	const listFolders = (accountId: string) =>
		withClient(accountId, async (client) => {
			const folders = await client.list();
			return folders
				.filter((folder) => !folder.flags?.has("\\Noselect"))
				.map((folder): MailFolder & { specialUse?: string } => ({
					path: folder.path,
					name: folder.name,
					role: folderRole(folder),
					specialUse: folder.specialUse,
				}));
		});

	const readMessage = async (
		accountId: string,
		folder: string,
		uid: number,
	): Promise<MailMessage | null> => {
		return withMailbox(accountId, folder, async (client) => {
			const meta = await client.fetchOne(
				String(uid),
				{ uid: true, flags: true },
				{ uid: true },
			);
			if (!meta) return null;
			const download = await client.download(String(uid), undefined, {
				uid: true,
			});
			if (!download || !("content" in download) || !download.content) {
				return null;
			}
			const parsed = (await simpleParser(
				download.content,
			)) as unknown as ParsedWithContent;
			lastParsed.set(accountId, { key: `${folder}:${uid}`, parsed });
			const seen = meta.flags?.has("\\Seen") ?? false;
			if (!seen) {
				await client.messageFlagsAdd(String(uid), ["\\Seen"], { uid: true });
			}
			return toMailMessage(
				{
					accountId,
					folder,
					uid,
					seen: true,
					flagged: meta.flags?.has("\\Flagged") ?? false,
				},
				parsed,
			);
		});
	};

	const parsedMessage = async (
		accountId: string,
		folder: string,
		uid: number,
	): Promise<ParsedWithContent> => {
		let cached = lastParsed.get(accountId);
		if (cached?.key !== `${folder}:${uid}`) {
			await readMessage(accountId, folder, uid);
			cached = lastParsed.get(accountId);
		}
		if (!cached) throw new MailError("missing", "Email not found");
		return cached.parsed;
	};

	const ROLE_ORDER = [
		"inbox",
		"drafts",
		"sent",
		"archive",
		"all",
		"junk",
		"trash",
	];

	return {
		onEvent(listener: (event: MailEvent) => void): () => void {
			events.on("event", listener);
			return () => events.off("event", listener);
		},

		unread() {
			const total = [...unread.values()].reduce((sum, count) => sum + count, 0);
			return { total, byAccount: Object.fromEntries(unread) };
		},

		/** Starts watchers for new accounts and stops those of removed ones. */
		sync() {
			const ids = new Set(deps.getAccounts().map((item) => item.id));
			for (const id of watchers.keys()) if (!ids.has(id)) stopWatcher(id);
			for (const id of ids) if (!watchers.has(id)) startWatcher(id);
		},

		restart(accountId: string) {
			stopWatcher(accountId);
			if (deps.getAccounts().some((item) => item.id === accountId)) {
				startWatcher(accountId);
			}
		},

		stopAll() {
			for (const id of [...watchers.keys()]) stopWatcher(id);
		},

		/** Signs in to IMAP and SMTP; throws a MailError when either fails. */
		async test(target: MailAccount, pass: string): Promise<void> {
			const client = newClient(target, pass);
			client.on("error", () => {});
			try {
				await client.connect();
				await client.logout();
			} catch (error) {
				throw toMailError(error);
			}
			const transport = nodemailer.createTransport({
				host: target.smtp.host,
				port: target.smtp.port,
				secure: target.smtp.secure,
				auth: { user: target.username, pass },
			});
			try {
				await transport.verify();
			} catch (error) {
				const code = (error as { code?: string })?.code;
				throw new MailError(
					code === "EAUTH" ? "auth" : "connect",
					error instanceof Error ? error.message : String(error),
				);
			} finally {
				transport.close();
			}
		},

		async folders(accountId: string): Promise<MailFolder[]> {
			const folders = await listFolders(accountId);
			const rank = (folder: MailFolder) => {
				const index = folder.role ? ROLE_ORDER.indexOf(folder.role) : -1;
				return index === -1 ? ROLE_ORDER.length : index;
			};
			return folders
				.map(({ path: folderPath, name, role }) => ({
					path: folderPath,
					name,
					role,
				}))
				.sort((a, b) => rank(a) - rank(b) || a.name.localeCompare(b.name));
		},

		/** The newest `limit` emails of a folder, optionally only unread, starred or matching a search. */
		async messages(
			accountId: string,
			folder: string,
			options: {
				query?: string;
				filter?: "all" | "unread" | "flagged";
				limit?: number;
			} = {},
		): Promise<{ messages: MailSummary[]; hasMore: boolean }> {
			const target = account(accountId);
			const limit = Math.min(
				Math.max(options.limit ?? MAIL_LIST_LIMIT, 1),
				MAIL_MAX_LIST,
			);
			const query = options.query?.trim();
			const filter = options.filter ?? "all";
			const fields = {
				uid: true,
				envelope: true,
				flags: true,
				internalDate: true,
			};
			return withMailbox(accountId, folder, async (client) => {
				let fetched: FetchedMessage[];
				let hasMore: boolean;
				if (!query && filter === "all") {
					const exists = client.mailbox ? client.mailbox.exists : 0;
					if (exists === 0) return { messages: [], hasMore: false };
					fetched = (await client.fetchAll(
						`${Math.max(1, exists - limit + 1)}:*`,
						fields,
					)) as FetchedMessage[];
					hasMore = exists > limit;
				} else {
					const criteria: Record<string, unknown> = {};
					if (filter === "unread") criteria.seen = false;
					if (filter === "flagged") criteria.flagged = true;
					if (query) {
						if (target.provider === "gmail") criteria.gmraw = query;
						else
							criteria.or = [
								{ subject: query },
								{ from: query },
								{ to: query },
								{ body: query },
							];
					}
					if (Object.keys(criteria).length === 0) criteria.all = true;
					const found = await client.search(criteria, { uid: true });
					const uids = Array.isArray(found) ? found : [];
					const latest = uids.slice(-limit);
					hasMore = uids.length > limit;
					fetched =
						latest.length === 0
							? []
							: ((await client.fetchAll(latest.join(","), fields, {
									uid: true,
								})) as FetchedMessage[]);
				}
				return {
					messages: fetched
						.map((message) => toMailSummary(accountId, folder, message))
						.sort((a, b) => b.uid - a.uid),
					hasMore,
				};
			});
		},

		message: readMessage,

		async setSeen(
			accountId: string,
			folder: string,
			uids: number[],
			seen: boolean,
		) {
			const range = uids.join(",");
			await withMailbox(accountId, folder, async (client) => {
				if (seen) {
					await client.messageFlagsAdd(range, ["\\Seen"], { uid: true });
				} else {
					await client.messageFlagsRemove(range, ["\\Seen"], { uid: true });
				}
			});
			emit({ type: "changed", accountId, folder });
			await recountUnread(accountId).catch(() => {});
		},

		async move(
			accountId: string,
			folder: string,
			uids: number[],
			to: "archive" | "trash",
		): Promise<void> {
			const range = uids.join(",");
			const target = account(accountId);
			const folders = await listFolders(accountId);
			const destination =
				to === "archive"
					? archiveFolder(folders, target.provider)
					: trashFolder(folders);
			await withMailbox(accountId, folder, async (client) => {
				if (destination && destination !== folder) {
					await client.messageMove(range, destination, { uid: true });
				} else if (to === "trash") {
					await client.messageDelete(range, { uid: true });
				} else {
					throw new MailError("missing", "This account has no archive folder");
				}
			});
			emit({ type: "changed", accountId, folder });
			await recountUnread(accountId).catch(() => {});
		},

		async saveAttachment(
			accountId: string,
			folder: string,
			uid: number,
			index: number,
		): Promise<string> {
			const parsed = await parsedMessage(accountId, folder, uid);
			const attachment = parsed.attachments?.[index];
			if (!attachment) throw new MailError("missing", "Attachment not found");
			const name = path.basename(
				attachment.filename || `attachment-${index + 1}`,
			);
			const ext = path.extname(name);
			const base = name.slice(0, name.length - ext.length) || "attachment";
			let file = path.join(deps.downloadsDir(), name);
			for (let n = 1; existsSync(file); n++) {
				file = path.join(deps.downloadsDir(), `${base} (${n})${ext}`);
			}
			await writeFile(file, attachment.content);
			return file;
		},

		async send(input: {
			accountId: string;
			to: string[];
			cc: string[];
			subject: string;
			text: string;
			/** My message as formatted HTML, when written in the editor. */
			html?: string;
			attachments: { filename: string; path: string }[];
			inReplyTo?: string;
			references?: string[];
			quote?: {
				accountId: string;
				folder: string;
				uid: number;
				mode: "reply" | "forward";
				header: string;
			};
		}): Promise<void> {
			const target = account(input.accountId);
			const pass = await password(input.accountId);
			let bodies: { text: string; html?: string } = {
				text: input.text,
				html: input.html,
			};
			const forwarded: {
				filename?: string;
				content: Buffer;
				contentType: string;
			}[] = [];
			if (input.quote) {
				const original = await parsedMessage(
					input.quote.accountId,
					input.quote.folder,
					input.quote.uid,
				);
				bodies = buildQuotedBodies({
					text: input.text,
					html: input.html,
					mode: input.quote.mode,
					header: input.quote.header,
					original: { text: original.text ?? "", html: original.html || null },
				});
				if (input.quote.mode === "forward") {
					for (const attachment of original.attachments ?? []) {
						if (attachment.related) continue;
						forwarded.push({
							filename: attachment.filename,
							content: attachment.content,
							contentType: attachment.contentType,
						});
					}
				}
			}
			const mail = {
				from: target.name
					? { name: target.name, address: target.email }
					: target.email,
				to: input.to,
				cc: input.cc.length > 0 ? input.cc : undefined,
				subject: input.subject,
				text: bodies.text,
				html: bodies.html,
				attachments: [...input.attachments, ...forwarded],
				inReplyTo: input.inReplyTo,
				references: input.references,
			};
			const transport = nodemailer.createTransport({
				host: target.smtp.host,
				port: target.smtp.port,
				secure: target.smtp.secure,
				auth: { user: target.username, pass },
			});
			try {
				await transport.sendMail(mail);
			} catch (error) {
				throw toMailError(error);
			} finally {
				transport.close();
			}
			const provider =
				target.provider === "custom" ? null : MAIL_PROVIDERS[target.provider];
			if (provider?.savesSentCopy) return;
			const sent = sentFolder(await listFolders(input.accountId));
			if (!sent) return;
			const raw = await new MailComposer(mail).compile().build();
			await withClient(input.accountId, (client) =>
				client.append(sent, raw, ["\\Seen"]),
			);
			emit({ type: "changed", accountId: input.accountId, folder: sent });
		},
	};
}

export type MailService = ReturnType<typeof createMailService>;
