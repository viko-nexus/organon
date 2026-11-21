import { observable } from "@trpc/server/observable";
import { app, BrowserWindow, webContents } from "electron";
import { appState } from "main/lib/app-state";
import {
	cleanMessagesSessionCache,
	clearMessagesSession,
	type MessagesEvent,
	messagesEvents,
	messagesHub,
	messagesStorage,
	prepareMessagesSession,
	readMessagesAvatars,
	saveMessagesAvatar,
	showMessagesNotification,
} from "main/lib/messages";
import {
	MESSAGES_MAX_ACCOUNTS,
	MESSAGES_SERVICE_IDS,
} from "shared/messages/catalog";
import {
	MESSAGES_MODES,
	type MessagesSettings,
	normalizeMessagesSettings,
} from "shared/messages/settings";
import { z } from "zod";
import { publicProcedure, router } from "../..";

const serviceSchema = z.object({
	id: z.enum(MESSAGES_SERVICE_IDS),
	account: z.number().int().min(1).max(MESSAGES_MAX_ACCOUNTS),
	enabled: z.boolean(),
	name: z.string().max(200).nullable(),
	mode: z.enum(MESSAGES_MODES as [string, ...string[]]),
	notifications: z.boolean(),
	sound: z.boolean(),
	showPreview: z.boolean(),
});

const settingsSchema = z.object({
	showInSidebar: z.boolean(),
	badgeScope: z.enum(["direct", "all"]),
	sleepAfterMinutes: z.number(),
	wakeEveryMinutes: z.number(),
	autoCleanCacheMb: z.number().nullable(),
	services: z.array(serviceSchema).max(30),
});

const partitionInput = z.object({ partition: z.string().min(1) });

const emitEvent = (event: MessagesEvent) => messagesEvents.emit("event", event);

function focusOwnerWindow(): void {
	const ownerId = messagesHub.ownerId();
	const window = ownerId === null ? null : BrowserWindow.fromId(ownerId);
	if (!window || window.isDestroyed()) return;
	if (window.isMinimized()) window.restore();
	window.show();
	window.focus();
}

/** Resident memory of each webview's process, in megabytes. */
function memoryByWebContents(ids: number[]): Record<number, number | null> {
	const byPid = new Map(
		app.getAppMetrics().map((metric) => [metric.pid, metric.memory]),
	);
	const result: Record<number, number | null> = {};
	for (const id of ids) {
		const contents = webContents.fromId(id);
		const memory =
			contents && !contents.isDestroyed()
				? byPid.get(contents.getOSProcessId())
				: undefined;
		result[id] = memory ? Math.round(memory.workingSetSize / 1024) : null;
	}
	return result;
}

export const createMessagesRouter = () => {
	return router({
		getSettings: publicProcedure.query(
			(): MessagesSettings =>
				normalizeMessagesSettings(appState.data.messagesState),
		),

		setSettings: publicProcedure
			.input(settingsSchema)
			.mutation(async ({ input }) => {
				const settings = normalizeMessagesSettings(input);
				appState.data.messagesState = settings;
				await appState.write();
				emitEvent({ type: "settings" });
				return settings;
			}),

		prepare: publicProcedure.input(partitionInput).mutation(({ input }) => {
			prepareMessagesSession(input.partition);
			return { ok: true as const };
		}),

		claimRuntime: publicProcedure.mutation(({ ctx }) => {
			if (!ctx.senderWindow) return { owner: false };
			return { owner: messagesHub.claim(ctx.senderWindow.id) };
		}),

		reportUnread: publicProcedure
			.input(z.object({ count: z.number().int().min(0), dot: z.boolean() }))
			.mutation(({ ctx, input }) => {
				if (ctx.senderWindow) {
					messagesHub.reportUnread(ctx.senderWindow.id, input);
				}
				return { ok: true as const };
			}),

		unread: publicProcedure.query(() => messagesHub.unread()),

		notify: publicProcedure
			.input(
				z.object({
					key: z.string().min(1),
					notificationId: z.number().int().nullable(),
					title: z.string().max(300),
					subtitle: z.string().max(300).optional(),
					body: z.string().max(2000),
					silent: z.boolean(),
				}),
			)
			.mutation(({ input }) => {
				const shown = showMessagesNotification(input, () => {
					focusOwnerWindow();
					emitEvent({
						type: "open",
						key: input.key,
						notificationId: input.notificationId,
					});
				});
				return { shown };
			}),

		memory: publicProcedure
			.input(z.object({ webContentsIds: z.array(z.number().int()).max(30) }))
			.query(({ input }) => memoryByWebContents(input.webContentsIds)),

		storage: publicProcedure
			.input(z.object({ partitions: z.array(z.string()).max(30) }))
			.query(async ({ input }) => {
				const result: Record<
					string,
					{ totalBytes: number; cacheBytes: number }
				> = {};
				for (const partition of input.partitions) {
					result[partition] = await messagesStorage(partition);
				}
				return result;
			}),

		cleanCache: publicProcedure
			.input(partitionInput)
			.mutation(async ({ input }) => {
				await cleanMessagesSessionCache(input.partition);
				return messagesStorage(input.partition);
			}),

		avatars: publicProcedure
			.input(z.object({ keys: z.array(z.string()).max(30) }))
			.query(({ input }) => readMessagesAvatars(input.keys)),

		saveAvatar: publicProcedure
			.input(
				z.object({
					key: z.string().min(1),
					source: z.string().max(1_000_000),
				}),
			)
			.mutation(({ input }) => saveMessagesAvatar(input.key, input.source)),

		clearData: publicProcedure
			.input(partitionInput)
			.mutation(async ({ input }) => {
				await clearMessagesSession(input.partition);
				return { ok: true as const };
			}),

		events: publicProcedure.subscription(() => {
			return observable<MessagesEvent>((emit) => {
				const onEvent = (event: MessagesEvent) => emit.next(event);
				messagesEvents.on("event", onEvent);
				return () => {
					messagesEvents.off("event", onEvent);
				};
			});
		}),
	});
};
