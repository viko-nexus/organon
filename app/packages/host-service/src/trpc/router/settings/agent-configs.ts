import { randomUUID } from "node:crypto";
import type { PromptTransport } from "@organon/shared/agent-prompt-launch";
import {
	getDefaultSeedPresets,
	getPresetById,
	type HostAgentPreset,
} from "@organon/shared/host-agent-presets";
import { TRPCError } from "@trpc/server";
import { asc, eq, inArray, or } from "drizzle-orm";
import { z } from "zod";
import type { HostDb, HostDbOrTx } from "../../../db";
import { hostAgentConfigs, hostRoles } from "../../../db/schema";
import {
	effectiveAgentRow,
	planLegacyRoleAdoption,
} from "../../../terminal-agents/agent-roles";
import { planRoleKeyAdoption } from "../../../terminal-agents/role-providers";
import { protectedProcedure, router } from "../../index";

const promptTransportSchema = z.enum(["argv", "stdin"]);

const argvSchema = z.array(z.string());
const envSchema = z.record(z.string(), z.string());

export interface HostAgentConfig {
	id: string;
	presetId: string;
	/** Built-in icon key to render, or null to fall back to `presetId`. */
	iconId: string | null;
	label: string;
	command: string;
	args: string[];
	promptTransport: PromptTransport;
	promptArgs: string[];
	/** Args that resume a previous session; the session id is appended after
	 * them. Empty when the agent has no id-based resume. */
	resumeArgs: string[];
	/** Args that clone a previous session. `{sessionId}` marks the id position;
	 * otherwise it is appended. Empty when native forks are unsupported. */
	forkArgs: string[];
	env: Record<string, string>;
	order: number;
	/** Set on a role: the provider agent it is a variant of. A role's launch
	 * fields above are already its provider's, followed by `roleArgs`. */
	parentId: string | null;
	/** The args a role adds after its provider's own; empty for providers. */
	roleArgs: string[];
	/** Set on a role row: the agent (`settings.roles`) it runs. */
	roleKey: string | null;
	/** False when the role's agent is switched off; true for providers. */
	roleEnabled: boolean;
}

interface HostAgentConfigRow {
	id: string;
	presetId: string;
	iconId: string | null;
	label: string;
	command: string;
	argsJson: string;
	promptTransport: string;
	promptArgsJson: string;
	resumeArgsJson: string;
	forkArgsJson: string;
	envJson: string;
	displayOrder: number;
	parentId: string | null;
	roleKey: string | null;
}

function parseArgv(value: string): string[] {
	let parsed: unknown;
	try {
		parsed = JSON.parse(value);
	} catch {
		return [];
	}
	if (
		!Array.isArray(parsed) ||
		parsed.some((item) => typeof item !== "string")
	) {
		return [];
	}
	return parsed as string[];
}

function parseEnv(value: string): Record<string, string> {
	let parsed: unknown;
	try {
		parsed = JSON.parse(value);
	} catch {
		return {};
	}
	if (
		parsed === null ||
		typeof parsed !== "object" ||
		Array.isArray(parsed) ||
		Object.values(parsed).some((item) => typeof item !== "string")
	) {
		return {};
	}
	return parsed as Record<string, string>;
}

function toOutput(
	row: HostAgentConfigRow,
	parent?: HostAgentConfigRow,
	disabledRoleKeys: ReadonlySet<string> = new Set(),
): HostAgentConfig {
	const effective = effectiveAgentRow(row, parent);
	return {
		id: effective.id,
		presetId: effective.presetId,
		iconId: effective.iconId ?? null,
		label: effective.label,
		command: effective.command,
		args: parseArgv(effective.argsJson),
		promptTransport: effective.promptTransport as PromptTransport,
		promptArgs: parseArgv(effective.promptArgsJson),
		resumeArgs: parseArgv(effective.resumeArgsJson),
		forkArgs: parseArgv(effective.forkArgsJson),
		env: parseEnv(effective.envJson),
		order: effective.displayOrder,
		parentId: row.parentId ?? null,
		roleArgs: row.parentId ? parseArgv(row.argsJson) : [],
		roleKey: row.roleKey ?? null,
		roleEnabled: !(row.roleKey && disabledRoleKeys.has(row.roleKey)),
	};
}

export function disabledRoleKeys(db: HostDbOrTx): Set<string> {
	return new Set(
		db
			.select({ key: hostRoles.key })
			.from(hostRoles)
			.where(eq(hostRoles.enabled, false))
			.all()
			.map((role) => role.key),
	);
}

export function toOutputs(
	rows: HostAgentConfigRow[],
	disabled: ReadonlySet<string> = new Set(),
): HostAgentConfig[] {
	const byId = new Map(rows.map((row) => [row.id, row]));
	return rows.map((row) =>
		toOutput(row, row.parentId ? byId.get(row.parentId) : undefined, disabled),
	);
}

export function getRow(
	db: HostDbOrTx,
	id: string,
): HostAgentConfigRow | undefined {
	return db
		.select()
		.from(hostAgentConfigs)
		.where(eq(hostAgentConfigs.id, id))
		.get();
}

/** One row as the API returns it, with its provider merged in for a role. */
export function outputFor(
	db: HostDbOrTx,
	row: HostAgentConfigRow,
): HostAgentConfig {
	return toOutput(
		row,
		row.parentId ? getRow(db, row.parentId) : undefined,
		disabledRoleKeys(db),
	);
}

/**
 * Gives role rows made before agents existed an agent (`host_roles`), so the
 * Agents list shows them. Idempotent: adopted rows have a `roleKey`.
 */
export function adoptRoleKeys(
	db: HostDbOrTx,
	rows: HostAgentConfigRow[],
): HostAgentConfigRow[] {
	const plans = planRoleKeyAdoption(rows);
	if (plans.length === 0) return rows;
	const now = Date.now();
	// Immediate: a deferred transaction that reads and then writes fails with
	// SQLITE_BUSY_SNAPSHOT when another process commits in between.
	db.transaction(
		(tx) => {
			const roles = tx.select().from(hostRoles).all();
			const known = new Set(roles.map((role) => role.key));
			let nextOrder =
				roles.length === 0
					? 0
					: Math.max(...roles.map((role) => role.displayOrder)) + 1;
			for (const plan of plans) {
				if (!known.has(plan.key)) {
					tx.insert(hostRoles)
						.values({
							key: plan.key,
							label: plan.label,
							displayOrder: nextOrder++,
						})
						.run();
					known.add(plan.key);
				}
				tx.update(hostAgentConfigs)
					.set({ roleKey: plan.key, updatedAt: now })
					.where(eq(hostAgentConfigs.id, plan.id))
					.run();
			}
		},
		{ behavior: "immediate" },
	);
	return listOrdered(db);
}

/**
 * Moves custom agents made before roles existed (`--agent` on a provider's
 * command) under that provider. Idempotent: adopted rows have a parent.
 */
function adoptLegacyRoles(
	db: HostDbOrTx,
	rows: HostAgentConfigRow[],
): HostAgentConfigRow[] {
	const plans = planLegacyRoleAdoption(rows);
	if (plans.length === 0) return rows;
	const now = Date.now();
	db.transaction((tx) => {
		for (const plan of plans) {
			tx.update(hostAgentConfigs)
				.set({
					parentId: plan.parentId,
					presetId: plan.presetId,
					argsJson: JSON.stringify(plan.args),
					updatedAt: now,
				})
				.where(eq(hostAgentConfigs.id, plan.id))
				.run();
		}
	});
	return listOrdered(db);
}

function rowFromPreset(
	preset: HostAgentPreset,
	displayOrder: number,
): typeof hostAgentConfigs.$inferInsert {
	return {
		id: randomUUID(),
		presetId: preset.presetId,
		iconId: null,
		label: preset.label,
		command: preset.command,
		argsJson: JSON.stringify(preset.args),
		promptTransport: preset.promptTransport,
		promptArgsJson: JSON.stringify(preset.promptArgs),
		resumeArgsJson: JSON.stringify(preset.resumeArgs),
		forkArgsJson: JSON.stringify(preset.forkArgs),
		envJson: JSON.stringify(preset.env),
		displayOrder,
	};
}

export function listOrdered(db: HostDbOrTx): HostAgentConfigRow[] {
	return db
		.select()
		.from(hostAgentConfigs)
		.orderBy(asc(hostAgentConfigs.displayOrder))
		.all();
}

/**
 * Exported for the sandbox boot: a freshly forked cloud workspace launches
 * an agent before any client has listed its agents, which is what normally
 * seeds the defaults.
 */
export function seedDefaultsIfEmpty(db: HostDbOrTx): HostAgentConfigRow[] {
	const existing = listOrdered(db);
	if (existing.length > 0) return existing;
	const seeds = getDefaultSeedPresets().map((preset, index) =>
		rowFromPreset(preset, index),
	);
	if (seeds.length === 0) return existing;
	db.insert(hostAgentConfigs).values(seeds).run();
	return listOrdered(db);
}

export function ensurePresetRow(db: HostDb, presetId: string): void {
	// The check, the highest order and the insert hold the write lock together:
	// the Rust front door adds agents too.
	db.transaction(
		(tx) => {
			const existing = seedDefaultsIfEmpty(tx);
			if (existing.some((row) => row.presetId === presetId && !row.parentId)) {
				return;
			}
			const preset = getPresetById(presetId);
			if (!preset) return;
			const nextOrder =
				Math.max(-1, ...existing.map((row) => row.displayOrder)) + 1;
			tx.insert(hostAgentConfigs)
				.values(rowFromPreset(preset, nextOrder))
				.run();
		},
		{ behavior: "immediate" },
	);
}

/**
 * Defaults are seeded once, when the table is empty, so an install that
 * predates a preset gaining fork support would keep an empty `forkArgs`
 * forever and silently offer no fork for a harness whose CLI can do it.
 *
 * Only rows still identical to their preset are filled in: if someone has
 * edited an agent's launch settings, their row is theirs. The one case this
 * cannot tell apart is an untouched agent whose fork args were deliberately
 * cleared, which comes back on the next read; re-enabling a menu item is a
 * small enough wrong to prefer over a schema change to record the intent.
 */
function backfillPresetForkArgs(
	db: HostDbOrTx,
	rows: HostAgentConfigRow[],
): HostAgentConfigRow[] {
	let changed = false;
	for (const row of rows) {
		const preset = forkArgsToFill(row);
		if (!preset) continue;
		db.update(hostAgentConfigs)
			.set({ forkArgsJson: JSON.stringify(preset.forkArgs) })
			.where(eq(hostAgentConfigs.id, row.id))
			.run();
		changed = true;
	}
	return changed ? listOrdered(db) : rows;
}

/** The preset whose fork args an untouched provider row still lacks, if any. */
function forkArgsToFill(row: HostAgentConfigRow): HostAgentPreset | undefined {
	// A role launches with its provider's fork args; its own are unused.
	if (row.parentId) return undefined;
	if (parseArgv(row.forkArgsJson).length > 0) return undefined;
	const preset = getPresetById(row.presetId);
	if (!preset || preset.forkArgs.length === 0) return undefined;
	return rowMatchesPresetLaunch(row, preset) ? preset : undefined;
}

/** Whether a row's launch settings are still exactly what the preset ships. */
function rowMatchesPresetLaunch(
	row: HostAgentConfigRow,
	preset: HostAgentPreset,
): boolean {
	const sameArgv = (json: string, args: string[]) => {
		const parsed = parseArgv(json);
		return (
			parsed.length === args.length &&
			parsed.every((value, index) => value === args[index])
		);
	};
	return (
		row.command === preset.command &&
		row.promptTransport === preset.promptTransport &&
		sameArgv(row.argsJson, preset.args) &&
		sameArgv(row.promptArgsJson, preset.promptArgs) &&
		sameArgv(row.resumeArgsJson, preset.resumeArgs)
	);
}

// An icon override is either a built-in icon key ("claude") or an uploaded
// `data:` image URI. Capped so an oversized upload can't bloat the per-machine
// SQLite DB — the client downscales images before sending.
const MAX_ICON_ID_LENGTH = 256 * 1024;
const iconIdSchema = z.string().trim().min(1).max(MAX_ICON_ID_LENGTH);
// `null` clears the icon override (fall back to `presetId`); a string sets it.
const iconIdPatchSchema = iconIdSchema.nullable();

const updatePatchSchema = z
	.object({
		label: z.string().trim().min(1).optional(),
		command: z.string().trim().min(1).optional(),
		args: argvSchema.optional(),
		promptTransport: promptTransportSchema.optional(),
		promptArgs: argvSchema.optional(),
		resumeArgs: argvSchema.optional(),
		forkArgs: argvSchema.optional(),
		env: envSchema.optional(),
		iconId: iconIdPatchSchema.optional(),
	})
	.refine(
		(patch) =>
			patch.label !== undefined ||
			patch.command !== undefined ||
			patch.args !== undefined ||
			patch.promptTransport !== undefined ||
			patch.promptArgs !== undefined ||
			patch.resumeArgs !== undefined ||
			patch.forkArgs !== undefined ||
			patch.env !== undefined ||
			patch.iconId !== undefined,
		{ message: "Patch must update at least one field" },
	);

const addInputSchema = z.object({
	label: z.string().trim().min(1),
	command: z.string().trim().min(1),
	args: argvSchema,
	promptTransport: promptTransportSchema,
	promptArgs: argvSchema,
	// Defaulted so an older desktop client that doesn't send it can still add.
	resumeArgs: argvSchema.default([]),
	forkArgs: argvSchema.default([]),
	env: envSchema,
	presetId: z.string().trim().min(1).optional(),
	iconId: iconIdSchema.optional(),
	/** Makes the new row a role of this provider; `args` are the role's own. */
	parentId: z.string().trim().min(1).optional(),
});

/** Rows as `list` returns them: defaults seeded, older roles adopted. */
export function prepareAgentRows(db: HostDb): HostAgentConfigRow[] {
	const rows = listOrdered(db);
	const hasWork =
		rows.length === 0 ||
		rows.some((row) => forkArgsToFill(row) !== undefined) ||
		planLegacyRoleAdoption(rows).length > 0 ||
		planRoleKeyAdoption(rows).length > 0;
	if (!hasWork) return rows;
	// Each step plans from rows it reads, then writes: read them again under
	// the write lock, so the Rust front door cannot change them in between.
	return db.transaction(
		(tx) =>
			adoptRoleKeys(
				tx,
				adoptLegacyRoles(
					tx,
					backfillPresetForkArgs(tx, seedDefaultsIfEmpty(tx)),
				),
			),
		{ behavior: "immediate" },
	);
}

export const agentConfigsRouter = router({
	/**
	 * List configured host agents in persisted order. Seeds bundled defaults
	 * on first call when no configs exist.
	 */
	list: protectedProcedure.query(({ ctx }) => {
		return toOutputs(prepareAgentRows(ctx.db), disabledRoleKeys(ctx.db));
	}),

	/**
	 * Insert a configured host-agent row. Callers pass the full launch shape;
	 * `presetId` is a free-form metadata tag the client uses for description
	 * lookup (and as the icon fallback), defaulting to `"custom"` when omitted.
	 * `iconId` optionally overrides the rendered icon with a built-in icon key
	 * (used by user-authored agents, whose `presetId` is `"custom"`). Duplicate
	 * `presetId` values are allowed — each row gets a fresh `id`.
	 */
	add: protectedProcedure.input(addInputSchema).mutation(({ ctx, input }) => {
		const id = randomUUID();
		// The parent, the highest order and the insert hold the write lock
		// together: the Rust front door adds and removes agents too.
		ctx.db.transaction(
			(tx) => {
				const parent = input.parentId ? getRow(tx, input.parentId) : undefined;
				if (input.parentId && (!parent || parent.parentId)) {
					throw new TRPCError({
						code: "BAD_REQUEST",
						message: "A role must belong to an existing provider agent",
					});
				}
				const orders = tx
					.select({ displayOrder: hostAgentConfigs.displayOrder })
					.from(hostAgentConfigs)
					.all();
				const nextOrder =
					orders.length === 0
						? 0
						: Math.max(...orders.map((row) => row.displayOrder)) + 1;
				tx.insert(hostAgentConfigs)
					.values({
						id,
						// A role takes its provider's preset, so account env, hooks and
						// session lookups treat it as that provider.
						presetId: parent ? parent.presetId : (input.presetId ?? "custom"),
						iconId: input.iconId ?? null,
						label: input.label,
						command: parent ? parent.command : input.command,
						argsJson: JSON.stringify(input.args),
						promptTransport: parent
							? parent.promptTransport
							: input.promptTransport,
						promptArgsJson: JSON.stringify(input.promptArgs),
						resumeArgsJson: JSON.stringify(input.resumeArgs),
						forkArgsJson: JSON.stringify(input.forkArgs),
						envJson: JSON.stringify(input.env),
						parentId: parent ? parent.id : null,
						displayOrder: nextOrder,
					})
					.run();
			},
			{ behavior: "immediate" },
		);
		const created = getRow(ctx.db, id);
		if (!created) {
			throw new TRPCError({
				code: "INTERNAL_SERVER_ERROR",
				message: "Failed to read back inserted host agent config",
			});
		}
		return outputFor(ctx.db, created);
	}),

	/**
	 * Update editable fields on an existing config. `presetId` and `order`
	 * are not mutable.
	 */
	update: protectedProcedure
		.input(
			z.object({
				id: z.string().min(1),
				patch: updatePatchSchema,
			}),
		)
		.mutation(({ ctx, input }) => {
			return ctx.db.transaction(
				(tx) => {
					const existing = tx
						.select()
						.from(hostAgentConfigs)
						.where(eq(hostAgentConfigs.id, input.id))
						.get();
					if (!existing) {
						throw new TRPCError({
							code: "NOT_FOUND",
							message: `Host agent config not found: ${input.id}`,
						});
					}
					if (
						existing.parentId &&
						(input.patch.command !== undefined ||
							input.patch.promptTransport !== undefined ||
							input.patch.promptArgs !== undefined ||
							input.patch.resumeArgs !== undefined ||
							input.patch.forkArgs !== undefined)
					) {
						throw new TRPCError({
							code: "BAD_REQUEST",
							message:
								"A role launches with its provider's command; change the provider instead",
						});
					}
					const update: Partial<typeof hostAgentConfigs.$inferInsert> = {
						updatedAt: Date.now(),
					};
					if (input.patch.label !== undefined) update.label = input.patch.label;
					if (input.patch.command !== undefined)
						update.command = input.patch.command;
					if (input.patch.args !== undefined)
						update.argsJson = JSON.stringify(input.patch.args);
					if (input.patch.promptTransport !== undefined)
						update.promptTransport = input.patch.promptTransport;
					if (input.patch.promptArgs !== undefined)
						update.promptArgsJson = JSON.stringify(input.patch.promptArgs);
					if (input.patch.resumeArgs !== undefined)
						update.resumeArgsJson = JSON.stringify(input.patch.resumeArgs);
					if (input.patch.forkArgs !== undefined)
						update.forkArgsJson = JSON.stringify(input.patch.forkArgs);
					if (input.patch.env !== undefined)
						update.envJson = JSON.stringify(input.patch.env);
					if (input.patch.iconId !== undefined)
						update.iconId = input.patch.iconId;
					tx.update(hostAgentConfigs)
						.set(update)
						.where(eq(hostAgentConfigs.id, input.id))
						.run();
					const updated = tx
						.select()
						.from(hostAgentConfigs)
						.where(eq(hostAgentConfigs.id, input.id))
						.get();
					if (!updated) {
						throw new TRPCError({
							code: "INTERNAL_SERVER_ERROR",
							message: "Failed to read back updated host agent config",
						});
					}
					return outputFor(tx, updated);
				},
				{ behavior: "immediate" },
			);
		}),

	/**
	 * Restore one configured built-in agent to the bundled definition while
	 * preserving its stable id and display order. This repairs stale defaults
	 * without replacing unrelated custom agents or breaking linked presets.
	 */
	restoreDefault: protectedProcedure
		.input(z.object({ id: z.string().min(1) }))
		.mutation(({ ctx, input }) => {
			return ctx.db.transaction(
				(tx) => {
					const existing = tx
						.select()
						.from(hostAgentConfigs)
						.where(eq(hostAgentConfigs.id, input.id))
						.get();
					if (!existing) {
						throw new TRPCError({
							code: "NOT_FOUND",
							message: `Host agent config not found: ${input.id}`,
						});
					}

					const preset = existing.parentId
						? undefined
						: getPresetById(existing.presetId);
					if (!preset) {
						throw new TRPCError({
							code: "BAD_REQUEST",
							message: `Agent config '${input.id}' has no bundled default`,
						});
					}

					tx.update(hostAgentConfigs)
						.set({
							iconId: null,
							label: preset.label,
							command: preset.command,
							argsJson: JSON.stringify(preset.args),
							promptTransport: preset.promptTransport,
							promptArgsJson: JSON.stringify(preset.promptArgs),
							resumeArgsJson: JSON.stringify(preset.resumeArgs),
							forkArgsJson: JSON.stringify(preset.forkArgs),
							envJson: JSON.stringify(preset.env),
							updatedAt: Date.now(),
						})
						.where(eq(hostAgentConfigs.id, input.id))
						.run();

					const restored = tx
						.select()
						.from(hostAgentConfigs)
						.where(eq(hostAgentConfigs.id, input.id))
						.get();
					if (!restored) {
						throw new TRPCError({
							code: "INTERNAL_SERVER_ERROR",
							message: "Failed to read back restored host agent config",
						});
					}
					return outputFor(tx, restored);
				},
				{ behavior: "immediate" },
			);
		}),

	/**
	 * Delete a single host agent config by id, with its roles when it is a
	 * provider. Throws NOT_FOUND if missing.
	 */
	remove: protectedProcedure
		.input(z.object({ id: z.string().min(1) }))
		.mutation(({ ctx, input }) => {
			return ctx.db.transaction(
				(tx) => {
					const existing = tx
						.select({ id: hostAgentConfigs.id })
						.from(hostAgentConfigs)
						.where(eq(hostAgentConfigs.id, input.id))
						.get();
					if (!existing) {
						throw new TRPCError({
							code: "NOT_FOUND",
							message: `Host agent config not found: ${input.id}`,
						});
					}
					tx.delete(hostAgentConfigs)
						.where(
							or(
								eq(hostAgentConfigs.id, input.id),
								eq(hostAgentConfigs.parentId, input.id),
							),
						)
						.run();
					return { success: true as const };
				},
				{ behavior: "immediate" },
			);
		}),

	/**
	 * Persist a new ordering. The submitted ids must match the current
	 * configured ids exactly — no additions, no removals, no duplicates.
	 * All updates run in a single transaction so a crash mid-loop can't
	 * leave displayOrder half-updated.
	 */
	reorder: protectedProcedure
		.input(z.object({ ids: z.array(z.string().min(1)).min(1) }))
		.mutation(({ ctx, input }) => {
			return ctx.db.transaction(
				(tx) => {
					const existing = listOrdered(tx);
					const existingIds = new Set(existing.map((row) => row.id));
					const inputIds = new Set(input.ids);
					if (inputIds.size !== input.ids.length) {
						throw new TRPCError({
							code: "BAD_REQUEST",
							message: "Reorder ids must be unique",
						});
					}
					if (
						existingIds.size !== inputIds.size ||
						input.ids.some((id) => !existingIds.has(id))
					) {
						throw new TRPCError({
							code: "BAD_REQUEST",
							message: "Reorder ids must match existing configs exactly",
						});
					}
					const now = Date.now();
					input.ids.forEach((id, index) => {
						tx.update(hostAgentConfigs)
							.set({ displayOrder: index, updatedAt: now })
							.where(eq(hostAgentConfigs.id, id))
							.run();
					});
					return toOutputs(listOrdered(tx), disabledRoleKeys(tx));
				},
				{ behavior: "immediate" },
			);
		}),

	/**
	 * Replace the current configs with the bundled defaults. Wrapped in a
	 * transaction so a crash between delete and insert can't leave the
	 * table empty.
	 */
	resetToDefaults: protectedProcedure.mutation(({ ctx }) => {
		// Immediate: a deferred transaction that reads, then writes fails at once
		// with SQLITE_BUSY while the Rust front door holds the write lock.
		ctx.db.transaction(
			(tx) => {
				const existing = tx
					.select({ id: hostAgentConfigs.id })
					.from(hostAgentConfigs)
					.all();
				if (existing.length > 0) {
					tx.delete(hostAgentConfigs)
						.where(
							inArray(
								hostAgentConfigs.id,
								existing.map((row) => row.id),
							),
						)
						.run();
				}
				const seeds = getDefaultSeedPresets().map((preset, index) =>
					rowFromPreset(preset, index),
				);
				if (seeds.length > 0) {
					tx.insert(hostAgentConfigs).values(seeds).run();
				}
			},
			{ behavior: "immediate" },
		);
		return toOutputs(listOrdered(ctx.db), disabledRoleKeys(ctx.db));
	}),
});
