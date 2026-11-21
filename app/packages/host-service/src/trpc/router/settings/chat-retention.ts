import { eq } from "drizzle-orm";
import { z } from "zod";
import type { HostDb } from "../../../db";
import { hostSettings } from "../../../db/schema";
import { protectedProcedure, router } from "../../index";

const HOST_SETTINGS_ID = 1;
const DAY_MS = 24 * 60 * 60 * 1000;

/** Three months, chosen by the owner on 2026-11-21. */
export const CHAT_RETENTION_DEFAULT_DAYS = 90;
/** The periods offered; 0 keeps chats forever. */
export const CHAT_RETENTION_CHOICES = [30, 90, 180, 365, 0] as const;

export function getChatRetentionDays(db: HostDb): number {
	const row = db
		.select({ days: hostSettings.chatRetentionDays })
		.from(hostSettings)
		.where(eq(hostSettings.id, HOST_SETTINGS_ID))
		.get();
	return row?.days ?? CHAT_RETENTION_DEFAULT_DAYS;
}

/** Chats with no activity before this time are deleted; null when kept forever. */
export function chatRetentionCutoff(days: number, now: number): number | null {
	return days > 0 ? now - days * DAY_MS : null;
}

/** How long chat.db keeps a chat with no activity. Stored in `host_settings`. */
export const chatRetentionRouter = router({
	get: protectedProcedure.query(({ ctx }) => ({
		days: getChatRetentionDays(ctx.db),
	})),

	set: protectedProcedure
		.input(
			z.object({
				days: z
					.number()
					.int()
					.refine((days) =>
						(CHAT_RETENTION_CHOICES as readonly number[]).includes(days),
					),
			}),
		)
		.mutation(({ ctx, input }) => {
			ctx.db
				.insert(hostSettings)
				.values({ id: HOST_SETTINGS_ID, chatRetentionDays: input.days })
				.onConflictDoUpdate({
					target: hostSettings.id,
					set: { chatRetentionDays: input.days },
				})
				.run();
			return { success: true as const };
		}),
});
