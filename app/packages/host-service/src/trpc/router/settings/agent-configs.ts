import { randomUUID } from "node:crypto";
import type { PromptTransport } from "@organon/shared/agent-prompt-launch";
import {
	getDefaultSeedPresets,
	getPresetById,
	type HostAgentPreset,
} from "@organon/shared/host-agent-presets";
import { TRPCError } from "@trpc/server";
import { and, asc, eq, inArray, isNull } from "drizzle-orm";
import { z } from "zod";
import type { HostDb, HostDbOrTx } from "../../../db";
import { hostAgentConfigs } from "../../../db/schema";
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

function toOutput(row: HostAgentConfigRow): HostAgentConfig {
	return {
		id: row.id,
		presetId: row.presetId,
		iconId: row.iconId ?? null,
		label: row.label,
		command: row.command,
		args: parseArgv(row.argsJson),
		promptTransport: row.promptTransport as PromptTransport,
		promptArgs: parseArgv(row.promptArgsJson),
		resumeArgs: parseArgv(row.resumeArgsJson),
		forkArgs: parseArgv(row.forkArgsJson),
		env: parseEnv(row.envJson),
		order: row.displayOrder,
	};
}

/** A role row of an earlier version is never an agent config. */
const notARole = isNull(hostAgentConfigs.parentId);

function getRow(db: HostDbOrTx, id: string): HostAgentConfigRow | undefined {
	return db
		.select()
		.from(hostAgentConfigs)
		.where(and(eq(hostAgentConfigs.id, id), notARole))
		.get();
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

function listOrdered(db: HostDbOrTx): HostAgentConfigRow[] {
	return db
		.select()
		.from(hostAgentConfigs)
		.where(notARole)
		.orderBy(asc(hostAgentConfigs.displayOrder))
		.all();
}

/**
 * Exported for sessions: one can launch an agent before any client has
 * listed its agents, which is what normally seeds the defaults.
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

/**
 * `seedDefaultsIfEmpty` with the check and the insert under the write lock: the
 * Rust front door seeds an empty table too. A table with rows, the usual case,
 * is read without the lock, so a busy writer does not hold the caller up.
 */
export function seedDefaultsLocked(db: HostDb): void {
	if (listOrdered(db).length > 0) return;
	db.transaction((tx) => seedDefaultsIfEmpty(tx), { behavior: "immediate" });
}

export function ensurePresetRow(db: HostDb, presetId: string): void {
	// The check, the highest order and the insert hold the write lock together:
	// the Rust front door adds agents too.
	db.transaction(
		(tx) => {
			const existing = seedDefaultsIfEmpty(tx);
			if (existing.some((row) => row.presetId === presetId)) {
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
});

/** Rows as `list` returns them: defaults seeded. */
function prepareAgentRows(db: HostDb): HostAgentConfigRow[] {
	const rows = listOrdered(db);
	const hasWork =
		rows.length === 0 || rows.some((row) => forkArgsToFill(row) !== undefined);
	if (!hasWork) return rows;
	// Each step plans from rows it reads, then writes: read them again under
	// the write lock, so the Rust front door cannot change them in between.
	return db.transaction(
		(tx) => backfillPresetForkArgs(tx, seedDefaultsIfEmpty(tx)),
		{ behavior: "immediate" },
	);
}

export const agentConfigsRouter = router({
	/**
	 * List configured host agents in persisted order. Seeds bundled defaults
	 * on first call when no configs exist.
	 */
	list: protectedProcedure.query(({ ctx }) => {
		return prepareAgentRows(ctx.db).map(toOutput);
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
						presetId: input.presetId ?? "custom",
						iconId: input.iconId ?? null,
						label: input.label,
						command: input.command,
						argsJson: JSON.stringify(input.args),
						promptTransport: input.promptTransport,
						promptArgsJson: JSON.stringify(input.promptArgs),
						resumeArgsJson: JSON.stringify(input.resumeArgs),
						forkArgsJson: JSON.stringify(input.forkArgs),
						envJson: JSON.stringify(input.env),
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
		return toOutput(created);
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
					const existing = getRow(tx, input.id);
					if (!existing) {
						throw new TRPCError({
							code: "NOT_FOUND",
							message: `Host agent config not found: ${input.id}`,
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
					const updated = getRow(tx, input.id);
					if (!updated) {
						throw new TRPCError({
							code: "INTERNAL_SERVER_ERROR",
							message: "Failed to read back updated host agent config",
						});
					}
					return toOutput(updated);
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
					const existing = getRow(tx, input.id);
					if (!existing) {
						throw new TRPCError({
							code: "NOT_FOUND",
							message: `Host agent config not found: ${input.id}`,
						});
					}

					const preset = getPresetById(existing.presetId);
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

					const restored = getRow(tx, input.id);
					if (!restored) {
						throw new TRPCError({
							code: "INTERNAL_SERVER_ERROR",
							message: "Failed to read back restored host agent config",
						});
					}
					return toOutput(restored);
				},
				{ behavior: "immediate" },
			);
		}),

	/**
	 * Delete a single host agent config by id. Throws NOT_FOUND if missing.
	 */
	remove: protectedProcedure
		.input(z.object({ id: z.string().min(1) }))
		.mutation(({ ctx, input }) => {
			return ctx.db.transaction(
				(tx) => {
					const existing = getRow(tx, input.id);
					if (!existing) {
						throw new TRPCError({
							code: "NOT_FOUND",
							message: `Host agent config not found: ${input.id}`,
						});
					}
					tx.delete(hostAgentConfigs)
						.where(eq(hostAgentConfigs.id, input.id))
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
					return listOrdered(tx).map(toOutput);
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
		return listOrdered(ctx.db).map(toOutput);
	}),
});
