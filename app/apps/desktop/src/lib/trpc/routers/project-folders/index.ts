import { lstat, rename } from "node:fs/promises";
import {
	projectFolderAssignments,
	projectFolderSettings,
} from "@organon/local-db";
import { TRPCError } from "@trpc/server";
import { eq } from "drizzle-orm";
import { shell } from "electron";
import { localDb } from "main/lib/local-db";
import {
	createDiskFolder,
	isEmptyFolder,
	renameDiskFolder,
	trashEmptyFolder,
} from "main/lib/project-folders/disk-folders";
import { z } from "zod";
import { publicProcedure, router } from "../..";

const folderKey = z.string().min(1).max(4096);

/** A folder's key is its path with `/` separators (D-16). */
const keyOfPath = (path: string) => path.replaceAll("\\", "/");

function settingOf(key: string) {
	return localDb
		.select()
		.from(projectFolderSettings)
		.where(eq(projectFolderSettings.folderKey, key))
		.get();
}

/** Runs a disk change and turns its refusal into a message the UI shows. */
async function onDisk<T>(change: () => Promise<T>): Promise<T> {
	try {
		return await change();
	} catch (error) {
		throw new TRPCError({
			code: "BAD_REQUEST",
			message: error instanceof Error ? error.message : String(error),
		});
	}
}

type Tx = Parameters<Parameters<typeof localDb.transaction>[0]>[0];

/** Removes the settings and hand-made moves stored for a folder path. */
function clearRowsAt(tx: Tx, key: string) {
	tx.delete(projectFolderSettings)
		.where(eq(projectFolderSettings.folderKey, key))
		.run();
	tx.delete(projectFolderAssignments)
		.where(eq(projectFolderAssignments.folderKey, key))
		.run();
}

function setDisplayName(key: string, displayName: string | null) {
	localDb
		.insert(projectFolderSettings)
		.values({ folderKey: key, displayName, updatedAt: Date.now() })
		.onConflictDoUpdate({
			target: projectFolderSettings.folderKey,
			set: { displayName, updatedAt: Date.now() },
		})
		.run();
}

/** Sidebar project folders (decisions D-16 and D-67), kept in local SQLite. */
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

		/** Makes a folder on disk, shown in the sidebar even while empty. */
		create: publicProcedure
			.input(
				z.object({
					parentPath: z.string().min(1).max(4096),
					name: z.string().max(200),
				}),
			)
			.mutation(async ({ input }) => {
				const path = await onDisk(() =>
					createDiskFolder(input.parentPath, input.name),
				);
				const key = keyOfPath(path);
				localDb.transaction((tx) => {
					// The path was free on disk, so rows left at it belong to a folder
					// removed outside Organon; the new folder starts clean.
					clearRowsAt(tx, key);
					tx.insert(projectFolderSettings)
						.values({
							folderKey: key,
							createdInApp: true,
							updatedAt: Date.now(),
						})
						.run();
				});
				return { folderKey: key };
			}),

		/**
		 * A folder made in Organon that is still empty is renamed on disk.
		 * Any other folder gets a display name, as before: renaming it on disk
		 * would move the repositories inside it.
		 */
		rename: publicProcedure
			.input(
				z.object({
					folderKey,
					displayName: z.string().max(200).nullable(),
				}),
			)
			.mutation(async ({ input }) => {
				const displayName = input.displayName?.trim() || null;
				const setting = settingOf(input.folderKey);
				const renamesOnDisk =
					displayName !== null &&
					setting?.createdInApp === true &&
					(await isEmptyFolder(input.folderKey).catch(() => false));
				if (!renamesOnDisk) {
					setDisplayName(input.folderKey, displayName);
					return { folderKey: input.folderKey };
				}
				const path = await onDisk(() =>
					renameDiskFolder(input.folderKey, displayName),
				);
				const key = keyOfPath(path);
				if (key === input.folderKey) return { folderKey: key };
				try {
					localDb.transaction((tx) => {
						// The new path was free on disk; rows left there are stale.
						clearRowsAt(tx, key);
						tx.delete(projectFolderSettings)
							.where(eq(projectFolderSettings.folderKey, input.folderKey))
							.run();
						tx.insert(projectFolderSettings)
							.values({
								folderKey: key,
								isCollapsed: setting?.isCollapsed ?? false,
								createdInApp: true,
								updatedAt: Date.now(),
							})
							.run();
						tx.update(projectFolderAssignments)
							.set({ folderKey: key, updatedAt: Date.now() })
							.where(eq(projectFolderAssignments.folderKey, input.folderKey))
							.run();
					});
				} catch (error) {
					// Put the folder back, so disk and sidebar still agree.
					await rename(path, input.folderKey).catch(() => {});
					throw error;
				}
				return { folderKey: key };
			}),

		/**
		 * Moves an empty folder made in Organon to the Trash. A folder that
		 * still shows projects moved into it by hand is refused, like one that
		 * holds files.
		 */
		remove: publicProcedure
			.input(z.object({ folderKey }))
			.mutation(async ({ input }) => {
				const setting = settingOf(input.folderKey);
				if (!setting?.createdInApp) {
					throw new TRPCError({
						code: "BAD_REQUEST",
						message: "Only a folder made with New folder can be deleted here.",
					});
				}
				const moved = localDb
					.select()
					.from(projectFolderAssignments)
					.where(eq(projectFolderAssignments.folderKey, input.folderKey))
					.all();
				if (moved.length > 0) {
					throw new TRPCError({
						code: "BAD_REQUEST",
						message:
							"The folder still shows projects moved into it. Move them out first.",
					});
				}
				// A folder already removed outside Organon only leaves its rows.
				if (await lstat(input.folderKey).catch(() => null)) {
					await onDisk(() =>
						trashEmptyFolder(input.folderKey, {
							trash: (path) => shell.trashItem(path),
						}),
					);
				}
				localDb.transaction((tx) => clearRowsAt(tx, input.folderKey));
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
