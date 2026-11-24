import { randomUUID } from "node:crypto";
import { TRPCError } from "@trpc/server";
import { and, asc, eq, isNull } from "drizzle-orm";
import { z } from "zod";
import type { HostDb, HostDbOrTx } from "../../../db";
import { hostAgentConfigs, hostRoles } from "../../../db/schema";
import {
	claudeConfigDir,
	ensureClaudeRoleFiles,
} from "../../../terminal-agents/claude-roles";
import {
	ROLE_SUPPORTED_PRESET_IDS,
	roleLaunchArgs,
	slugifyRoleKey,
	uniqueRoleKey,
} from "../../../terminal-agents/role-providers";
import { protectedProcedure, router } from "../../index";
import { listOrdered, prepareAgentRows } from "./agent-configs";

export interface HostRole {
	key: string;
	label: string;
	enabled: boolean;
	order: number;
	/** The role row this agent has under each provider it runs on. */
	providers: Array<{ providerId: string; configId: string }>;
}

export interface HostRolesList {
	roles: HostRole[];
	/** Provider preset ids that can run agents. */
	supportedPresetIds: string[];
}

const keySchema = z.string().regex(/^[a-z0-9][a-z0-9_-]*$/);

function listRoles(db: HostDb): HostRolesList {
	const rows = prepareAgentRows(db);
	const roles = db
		.select()
		.from(hostRoles)
		.orderBy(asc(hostRoles.displayOrder))
		.all();
	return {
		roles: roles.map((role) => ({
			key: role.key,
			label: role.label,
			enabled: role.enabled,
			order: role.displayOrder,
			providers: rows
				.filter((row) => row.roleKey === role.key && row.parentId)
				.map((row) => ({
					providerId: row.parentId as string,
					configId: row.id,
				})),
		})),
		supportedPresetIds: [...ROLE_SUPPORTED_PRESET_IDS],
	};
}

function getRole(db: HostDbOrTx, key: string) {
	const role = db.select().from(hostRoles).where(eq(hostRoles.key, key)).get();
	if (!role) {
		throw new TRPCError({
			code: "NOT_FOUND",
			message: `Agent not found: ${key}`,
		});
	}
	return role;
}

/** Adds the agent's row under a provider, with the args that provider needs. */
async function runOnProvider(
	db: HostDb,
	role: { key: string; label: string },
	providerId: string,
): Promise<void> {
	const provider = db
		.select()
		.from(hostAgentConfigs)
		.where(
			and(
				eq(hostAgentConfigs.id, providerId),
				isNull(hostAgentConfigs.parentId),
			),
		)
		.get();
	if (!provider) {
		throw new TRPCError({
			code: "NOT_FOUND",
			message: `Provider not found: ${providerId}`,
		});
	}
	const configDir = claudeConfigDir();
	const args = roleLaunchArgs(provider.presetId, role.key, configDir);
	if (!args) {
		throw new TRPCError({
			code: "BAD_REQUEST",
			message: `${provider.label} cannot run agents yet`,
		});
	}
	const existing = db
		.select({ id: hostAgentConfigs.id })
		.from(hostAgentConfigs)
		.where(
			and(
				eq(hostAgentConfigs.parentId, providerId),
				eq(hostAgentConfigs.roleKey, role.key),
			),
		)
		.get();
	if (existing) return;
	if (provider.presetId === "claude") {
		await ensureClaudeRoleFiles(configDir, role.key, role.label);
	}
	// The checks run again under the write lock, with the highest order and the
	// insert: the role files were written in between, and another call here or
	// the Rust front door may have added the row or removed the provider.
	db.transaction(
		(tx) => {
			const stillThere = tx
				.select({ id: hostAgentConfigs.id })
				.from(hostAgentConfigs)
				.where(
					and(
						eq(hostAgentConfigs.id, providerId),
						isNull(hostAgentConfigs.parentId),
					),
				)
				.get();
			if (!stillThere) {
				throw new TRPCError({
					code: "NOT_FOUND",
					message: `Provider not found: ${providerId}`,
				});
			}
			const added = tx
				.select({ id: hostAgentConfigs.id })
				.from(hostAgentConfigs)
				.where(
					and(
						eq(hostAgentConfigs.parentId, providerId),
						eq(hostAgentConfigs.roleKey, role.key),
					),
				)
				.get();
			if (added) return;
			const rows = tx
				.select({ displayOrder: hostAgentConfigs.displayOrder })
				.from(hostAgentConfigs)
				.all();
			const nextOrder =
				rows.length === 0
					? 0
					: Math.max(...rows.map((row) => row.displayOrder)) + 1;
			tx.insert(hostAgentConfigs)
				.values({
					id: randomUUID(),
					presetId: provider.presetId,
					iconId: null,
					label: role.label,
					command: provider.command,
					argsJson: JSON.stringify(args),
					promptTransport: provider.promptTransport,
					parentId: provider.id,
					roleKey: role.key,
					displayOrder: nextOrder,
				})
				.run();
		},
		{ behavior: "immediate" },
	);
}

/**
 * Agents (Developer, Tester, …) defined once. Each provider an agent runs on
 * has a role row under it, which the workspace bar's provider menu lists.
 */
export const rolesRouter = router({
	list: protectedProcedure.query(({ ctx }) => listRoles(ctx.db)),

	/** Creates an agent and runs it on every provider that supports agents. */
	create: protectedProcedure
		.input(z.object({ label: z.string().trim().min(1).max(80) }))
		.mutation(async ({ ctx, input }) => {
			const key = ctx.db.transaction(
				(tx) => {
					const roles = tx.select().from(hostRoles).all();
					const key = uniqueRoleKey(
						slugifyRoleKey(input.label),
						new Set(roles.map((role) => role.key)),
					);
					const order =
						roles.length === 0
							? 0
							: Math.max(...roles.map((role) => role.displayOrder)) + 1;
					tx.insert(hostRoles)
						.values({ key, label: input.label, displayOrder: order })
						.run();
					return key;
				},
				{ behavior: "immediate" },
			);
			const providers = listOrdered(ctx.db).filter(
				(row) =>
					!row.parentId && ROLE_SUPPORTED_PRESET_IDS.includes(row.presetId),
			);
			for (const provider of providers) {
				await runOnProvider(ctx.db, { key, label: input.label }, provider.id);
			}
			return { key };
		}),

	update: protectedProcedure
		.input(
			z.object({
				key: keySchema,
				label: z.string().trim().min(1).max(80).optional(),
				enabled: z.boolean().optional(),
			}),
		)
		.mutation(({ ctx, input }) => {
			const now = Date.now();
			ctx.db.transaction(
				(tx) => {
					getRole(tx, input.key);
					tx.update(hostRoles)
						.set({
							...(input.label !== undefined ? { label: input.label } : {}),
							...(input.enabled !== undefined
								? { enabled: input.enabled }
								: {}),
							updatedAt: now,
						})
						.where(eq(hostRoles.key, input.key))
						.run();
					if (input.label !== undefined) {
						tx.update(hostAgentConfigs)
							.set({ label: input.label, updatedAt: now })
							.where(eq(hostAgentConfigs.roleKey, input.key))
							.run();
					}
				},
				{ behavior: "immediate" },
			);
			return listRoles(ctx.db);
		}),

	/** Runs the agent on a provider, or stops running it there. */
	setProvider: protectedProcedure
		.input(
			z.object({
				key: keySchema,
				providerId: z.string().min(1),
				enabled: z.boolean(),
			}),
		)
		.mutation(async ({ ctx, input }) => {
			const role = getRole(ctx.db, input.key);
			if (input.enabled) {
				await runOnProvider(ctx.db, role, input.providerId);
			} else {
				ctx.db
					.delete(hostAgentConfigs)
					.where(
						and(
							eq(hostAgentConfigs.parentId, input.providerId),
							eq(hostAgentConfigs.roleKey, input.key),
						),
					)
					.run();
			}
			return listRoles(ctx.db);
		}),

	/** Runs every active agent on a provider; agents already there are left. */
	runAllOnProvider: protectedProcedure
		.input(z.object({ providerId: z.string().min(1) }))
		.mutation(async ({ ctx, input }) => {
			const active = ctx.db
				.select()
				.from(hostRoles)
				.where(eq(hostRoles.enabled, true))
				.orderBy(asc(hostRoles.displayOrder))
				.all();
			for (const role of active) {
				await runOnProvider(ctx.db, role, input.providerId);
			}
			return listRoles(ctx.db);
		}),

	/** Deletes the agent and its rows on every provider. Its files stay. */
	remove: protectedProcedure
		.input(z.object({ key: keySchema }))
		.mutation(({ ctx, input }) => {
			getRole(ctx.db, input.key);
			ctx.db.transaction((tx) => {
				tx.delete(hostAgentConfigs)
					.where(eq(hostAgentConfigs.roleKey, input.key))
					.run();
				tx.delete(hostRoles).where(eq(hostRoles.key, input.key)).run();
			});
			return listRoles(ctx.db);
		}),
});
