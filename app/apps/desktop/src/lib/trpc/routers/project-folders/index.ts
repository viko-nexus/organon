import {
	projectFolderAssignments,
	projectFolderSettings,
} from "@organon/local-db";
import { eq } from "drizzle-orm";
import { localDb } from "main/lib/local-db";
import { z } from "zod";
import { publicProcedure, router } from "../..";

const folderKey = z.string().min(1).max(4096);

/** Sidebar project folders (decision D-16), kept in local SQLite. */
export const createProjectFoldersRouter = () => {
	return router({
		list: publicProcedure.query(() => ({
			settings: localDb.select().from(projectFolderSettings).all(),
			assignments: localDb.select().from(projectFolderAssignments).all(),
		})),

		setCollapsed: publicProcedure
			.input(z.object({ folderKey, isCollapsed: z.boolean() }))
			.mutation(({ input }) => {
				localDb
					.insert(projectFolderSettings)
					.values({
						folderKey: input.folderKey,
						isCollapsed: input.isCollapsed,
						updatedAt: Date.now(),
					})
					.onConflictDoUpdate({
						target: projectFolderSettings.folderKey,
						set: { isCollapsed: input.isCollapsed, updatedAt: Date.now() },
					})
					.run();
				return { success: true };
			}),

		rename: publicProcedure
			.input(
				z.object({
					folderKey,
					displayName: z.string().max(200).nullable(),
				}),
			)
			.mutation(({ input }) => {
				const displayName = input.displayName?.trim() || null;
				localDb
					.insert(projectFolderSettings)
					.values({
						folderKey: input.folderKey,
						displayName,
						updatedAt: Date.now(),
					})
					.onConflictDoUpdate({
						target: projectFolderSettings.folderKey,
						set: { displayName, updatedAt: Date.now() },
					})
					.run();
				return { success: true };
			}),

		/** `folderKey: null` puts the project back under its repository's folder. */
		assign: publicProcedure
			.input(
				z.object({
					projectId: z.string().min(1),
					folderKey: folderKey.nullable(),
				}),
			)
			.mutation(({ input }) => {
				if (input.folderKey === null) {
					localDb
						.delete(projectFolderAssignments)
						.where(eq(projectFolderAssignments.projectId, input.projectId))
						.run();
					return { success: true };
				}
				localDb
					.insert(projectFolderAssignments)
					.values({
						projectId: input.projectId,
						folderKey: input.folderKey,
						updatedAt: Date.now(),
					})
					.onConflictDoUpdate({
						target: projectFolderAssignments.projectId,
						set: { folderKey: input.folderKey, updatedAt: Date.now() },
					})
					.run();
				return { success: true };
			}),
	});
};
