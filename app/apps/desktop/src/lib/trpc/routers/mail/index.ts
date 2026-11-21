import { randomUUID } from "node:crypto";
import { stat } from "node:fs/promises";
import path from "node:path";
import { TRPCError } from "@trpc/server";
import { observable } from "@trpc/server/observable";
import { dialog } from "electron";
import { appState } from "main/lib/app-state";
import {
	deleteMailAvatar,
	detectMailProvider,
	emitMailEvent,
	MailError,
	mailEvents,
	mailSecrets,
	mailService,
	mailSettings,
	readMailAvatars,
	saveMailAvatar,
	toMailError,
} from "main/lib/mail";
import {
	cleanMailPassword,
	detectProviderByDomain,
	MAIL_PROVIDER_IDS,
} from "shared/mail/providers";
import {
	isEmailAddress,
	type MailAccount,
	type MailSettings,
	normalizeMailSettings,
} from "shared/mail/settings";
import type { MailEvent } from "shared/mail/types";
import { z } from "zod";
import { publicProcedure, router } from "../..";

const MAX_ATTACHMENT_BYTES = 25 * 1000 * 1000;

const serverSchema = z.object({
	host: z.string().min(1).max(253),
	port: z.number().int().min(1).max(65535),
	secure: z.boolean(),
});

const accountInput = z.object({
	email: z.string().max(320),
	password: z.string().min(1).max(1000),
	name: z.string().max(120),
	username: z.string().max(320),
	provider: z.enum(MAIL_PROVIDER_IDS),
	imap: serverSchema,
	smtp: serverSchema,
});

const mailboxInput = z.object({
	accountId: z.string().min(1),
	folder: z.string().min(1).max(500),
});

const messageInput = mailboxInput.extend({ uid: z.number().int().positive() });

/** Files the user picked for an email; sending only accepts these. */
const pickedAttachments = new Map<string, { path: string; filename: string }>();

function asTrpcError(error: unknown): TRPCError {
	if (error instanceof MailError) {
		return new TRPCError({
			code: "BAD_REQUEST",
			message: error.message,
			cause: { kind: error.kind },
		});
	}
	return new TRPCError({
		code: "INTERNAL_SERVER_ERROR",
		message: error instanceof Error ? error.message : String(error),
	});
}

async function mailCall<T>(run: () => Promise<T>): Promise<T> {
	try {
		return await run();
	} catch (error) {
		throw asTrpcError(error);
	}
}

export type MailResult<T> =
	| { ok: true; value: T }
	| { ok: false; kind: MailError["kind"]; message: string };

/** Expected failures come back as data: errors lose their kind over IPC. */
async function mailResult<T>(run: () => Promise<T>): Promise<MailResult<T>> {
	try {
		return { ok: true, value: await run() };
	} catch (error) {
		const mailError = toMailError(error);
		return { ok: false, kind: mailError.kind, message: mailError.message };
	}
}

async function saveSettings(settings: MailSettings) {
	appState.data.mailState = normalizeMailSettings(settings);
	await appState.write();
	emitMailEvent({ type: "settings" });
}

export const createMailRouter = () => {
	return router({
		getSettings: publicProcedure.query(() => mailSettings()),

		setPreferences: publicProcedure
			.input(
				z.object({
					showInSidebar: z.boolean(),
					notifications: z.boolean(),
					sound: z.boolean(),
					showPreview: z.boolean(),
					loadRemoteImages: z.boolean(),
				}),
			)
			.mutation(async ({ input }) => {
				await saveSettings({ ...mailSettings(), ...input });
				return mailSettings();
			}),

		detect: publicProcedure
			.input(z.object({ email: z.string().max(320) }))
			.mutation(async ({ input }) => {
				const provider = await detectMailProvider(input.email);
				return provider
					? {
							provider: provider.id,
							name:
								provider.id === "gmail" &&
								!detectProviderByDomain(input.email.split("@")[1] ?? "")
									? "Google Workspace"
									: provider.name,
							imap: provider.imap,
							smtp: provider.smtp,
							needsAppPassword: provider.needsAppPassword,
							helpUrl: provider.helpUrl,
							appPasswordLength: provider.appPasswordLength ?? null,
						}
					: null;
			}),

		addAccount: publicProcedure.input(accountInput).mutation(({ input }) =>
			mailResult(async () => {
				const email = input.email.trim().toLowerCase();
				if (!isEmailAddress(email)) {
					throw new MailError("missing", "Not an email address");
				}
				const account: MailAccount = {
					id: randomUUID(),
					email,
					name: input.name.trim(),
					provider: input.provider,
					username: input.username.trim() || email,
					imap: input.imap,
					smtp: input.smtp,
				};
				const password = cleanMailPassword(account.provider, input.password);
				await mailService.test(account, password);
				await mailSecrets.set(account.id, password);
				const settings = mailSettings();
				await saveSettings({
					...settings,
					accounts: [...settings.accounts, account],
				});
				mailService.sync();
				return account;
			}),
		),

		updateAccount: publicProcedure
			.input(
				z.object({
					id: z.string().min(1),
					name: z.string().max(120),
					password: z.string().max(1000).optional(),
				}),
			)
			.mutation(({ input }) =>
				mailResult(async () => {
					const settings = mailSettings();
					const current = settings.accounts.find(
						(item) => item.id === input.id,
					);
					if (!current) throw new MailError("missing", "Unknown mail account");
					if (input.password) {
						const password = cleanMailPassword(
							current.provider,
							input.password,
						);
						await mailService.test(current, password);
						await mailSecrets.set(current.id, password);
					}
					await saveSettings({
						...settings,
						accounts: settings.accounts.map((item) =>
							item.id === input.id
								? { ...item, name: input.name.trim() }
								: item,
						),
					});
					if (input.password) mailService.restart(input.id);
					return { ok: true as const };
				}),
			),

		removeAccount: publicProcedure
			.input(z.object({ id: z.string().min(1) }))
			.mutation(async ({ input }) => {
				const settings = mailSettings();
				await saveSettings({
					...settings,
					accounts: settings.accounts.filter((item) => item.id !== input.id),
				});
				await mailSecrets.delete(input.id);
				await deleteMailAvatar(input.id);
				mailService.sync();
				return { ok: true as const };
			}),

		avatars: publicProcedure
			.input(z.object({ accountIds: z.array(z.string()).max(50) }))
			.query(({ input }) => readMailAvatars(input.accountIds)),

		pickAvatar: publicProcedure
			.input(z.object({ accountId: z.string().min(1) }))
			.mutation(async ({ ctx, input }) => {
				const options = {
					properties: ["openFile" as const],
					filters: [
						{
							name: "Images",
							extensions: ["png", "jpg", "jpeg", "heic", "gif", "webp"],
						},
					],
				};
				const result = ctx.senderWindow
					? await dialog.showOpenDialog(ctx.senderWindow, options)
					: await dialog.showOpenDialog(options);
				const file = result.filePaths[0];
				if (result.canceled || !file) return { avatar: null };
				return { avatar: await saveMailAvatar(input.accountId, file) };
			}),

		removeAvatar: publicProcedure
			.input(z.object({ accountId: z.string().min(1) }))
			.mutation(async ({ input }) => {
				await deleteMailAvatar(input.accountId);
				return { ok: true as const };
			}),

		folders: publicProcedure
			.input(z.object({ accountId: z.string().min(1) }))
			.query(({ input }) =>
				mailCall(() => mailService.folders(input.accountId)),
			),

		messages: publicProcedure
			.input(
				mailboxInput.extend({
					query: z.string().max(500).optional(),
					filter: z.enum(["all", "unread", "flagged"]).optional(),
					limit: z.number().int().min(1).max(500).optional(),
				}),
			)
			.query(({ input }) =>
				mailCall(() =>
					mailService.messages(input.accountId, input.folder, {
						query: input.query,
						filter: input.filter,
						limit: input.limit,
					}),
				),
			),

		message: publicProcedure
			.input(messageInput)
			.query(({ input }) =>
				mailCall(() =>
					mailService.message(input.accountId, input.folder, input.uid),
				),
			),

		setSeen: publicProcedure
			.input(
				mailboxInput.extend({
					uids: z.array(z.number().int().positive()).min(1).max(500),
					seen: z.boolean(),
				}),
			)
			.mutation(({ input }) =>
				mailCall(() =>
					mailService.setSeen(
						input.accountId,
						input.folder,
						input.uids,
						input.seen,
					),
				),
			),

		move: publicProcedure
			.input(
				mailboxInput.extend({
					uids: z.array(z.number().int().positive()).min(1).max(500),
					to: z.enum(["archive", "trash"]),
				}),
			)
			.mutation(({ input }) =>
				mailCall(() =>
					mailService.move(input.accountId, input.folder, input.uids, input.to),
				),
			),

		saveAttachment: publicProcedure
			.input(messageInput.extend({ index: z.number().int().min(0) }))
			.mutation(({ input }) =>
				mailCall(async () => ({
					path: await mailService.saveAttachment(
						input.accountId,
						input.folder,
						input.uid,
						input.index,
					),
				})),
			),

		pickAttachments: publicProcedure.mutation(async ({ ctx }) => {
			const options = { properties: ["openFile", "multiSelections"] as const };
			const result = ctx.senderWindow
				? await dialog.showOpenDialog(ctx.senderWindow, {
						properties: [...options.properties],
					})
				: await dialog.showOpenDialog({ properties: [...options.properties] });
			if (result.canceled) return [];
			const picked: { id: string; filename: string; size: number }[] = [];
			for (const filePath of result.filePaths) {
				const info = await stat(filePath).catch(() => null);
				if (!info?.isFile() || info.size > MAX_ATTACHMENT_BYTES) continue;
				const id = randomUUID();
				const filename = path.basename(filePath);
				pickedAttachments.set(id, { path: filePath, filename });
				picked.push({ id, filename, size: info.size });
			}
			return picked;
		}),

		send: publicProcedure
			.input(
				z.object({
					accountId: z.string().min(1),
					to: z.array(z.string().max(320)).min(1).max(100),
					cc: z.array(z.string().max(320)).max(100),
					subject: z.string().max(1000),
					text: z.string().max(1_000_000),
					html: z.string().max(2_000_000).optional(),
					attachmentIds: z.array(z.string()).max(20),
					inReplyTo: z.string().max(1000).optional(),
					references: z.array(z.string().max(1000)).max(100).optional(),
					quote: z
						.object({
							accountId: z.string().min(1),
							folder: z.string().min(1).max(500),
							uid: z.number().int().positive(),
							mode: z.enum(["reply", "forward"]),
							header: z.string().max(5000),
						})
						.optional(),
				}),
			)
			.mutation(({ input }) =>
				mailResult(async () => {
					for (const address of [...input.to, ...input.cc]) {
						if (!isEmailAddress(address.trim())) {
							throw new MailError(
								"missing",
								`Not an email address: ${address}`,
							);
						}
					}
					const attachments = input.attachmentIds.map((id) => {
						const file = pickedAttachments.get(id);
						if (!file) throw new MailError("missing", "Attachment not found");
						return file;
					});
					await mailService.send({
						accountId: input.accountId,
						to: input.to.map((address) => address.trim()),
						cc: input.cc.map((address) => address.trim()),
						subject: input.subject,
						text: input.text,
						html: input.html,
						attachments,
						inReplyTo: input.inReplyTo,
						references: input.references,
						quote: input.quote,
					});
					for (const id of input.attachmentIds) pickedAttachments.delete(id);
					return { ok: true as const };
				}),
			),

		unread: publicProcedure.query(() => mailService.unread()),

		events: publicProcedure.subscription(() => {
			return observable<MailEvent>((emit) => {
				const onEvent = (event: MailEvent) => emit.next(event);
				mailEvents.on("event", onEvent);
				return () => {
					mailEvents.off("event", onEvent);
				};
			});
		}),
	});
};
