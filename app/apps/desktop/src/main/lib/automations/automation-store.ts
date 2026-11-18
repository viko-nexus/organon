import { createHash } from "node:crypto";
import type {
	AutomationPromptSource,
	AutomationRunErrorCode,
	AutomationRunStatus,
	AutomationScheduleConfig,
	AutomationSessionKind,
	automationPromptVersions as automationPromptVersionsTable,
	automationRuns as automationRunsTable,
	automations as automationsTable,
	automationTriggers as automationTriggersTable,
	SelectAutomation,
	SelectAutomationPromptVersion,
	SelectAutomationTrigger,
} from "@organon/local-db";
import { nextOccurrenceAfter, rruleProblem } from "@organon/shared/rrule";
import {
	and,
	desc,
	eq,
	gte,
	inArray,
	isNotNull,
	isNull,
	lte,
	sql,
} from "drizzle-orm";
import type { BaseSQLiteDatabase } from "drizzle-orm/sqlite-core";

const PROMPT_VERSION_BUCKET_MS = 600_000;
const STATS_BUCKET_MS = 6 * 60 * 60 * 1000;
const STATS_BUCKET_COUNT = 28;
const FAILED_STATUSES: AutomationRunStatus[] = ["dispatch_failed"];
const MISSED_STATUSES: AutomationRunStatus[] = ["skipped_offline"];

// Any schema: production passes the full local-db schema, tests a bare database.
// biome-ignore lint/suspicious/noExplicitAny: drizzle's schema generic is invariant
export type AutomationDb = BaseSQLiteDatabase<"sync", unknown, any>;

export interface AutomationTables {
	automations: typeof automationsTable;
	automationTriggers: typeof automationTriggersTable;
	automationRuns: typeof automationRunsTable;
	automationPromptVersions: typeof automationPromptVersionsTable;
}

export interface AutomationIdentity {
	organizationId: string;
	userId: string;
}

export type AutomationStoreErrorCode =
	| "NOT_FOUND"
	| "BAD_REQUEST"
	| "PRECONDITION_FAILED";

export class AutomationStoreError extends Error {
	constructor(
		readonly code: AutomationStoreErrorCode,
		message: string,
	) {
		super(message);
		this.name = "AutomationStoreError";
	}
}

export interface ScheduleSummary {
	rrule: string | null;
	dtstart: Date | null;
	timezone: string | null;
	nextRunAt: Date | null;
}

export interface TriggerRecord {
	id: string;
	kind: "schedule";
	config: AutomationScheduleConfig;
	nextRunAt: Date | null;
}

export interface AutomationRecord
	extends Omit<SelectAutomation, "archivedAt" | "createdAt" | "updatedAt"> {
	archivedAt: Date | null;
	createdAt: Date;
	updatedAt: Date;
	schedule: ScheduleSummary;
	triggers: TriggerRecord[];
}

export interface ScheduleDraft {
	id?: string;
	config: AutomationScheduleConfig;
}

interface AutomationFields {
	name: string;
	prompt: string;
	agent: string;
	targetHostId?: string | null;
	v2ProjectId?: string | null;
	v2WorkspaceId?: string | null;
	tags?: string[];
	group?: string | null;
	continueAgentSession?: boolean;
	reuseWorkspace?: boolean;
	/** The whole schedule set. Rows keep their id so an unchanged recurrence keeps its next run. */
	triggers?: ScheduleDraft[];
}

export type CreateAutomationInput = AutomationFields;
export type UpdateAutomationInput = Partial<AutomationFields> & { id: string };

export interface PromptVersionRecord {
	id: string;
	automationId: string;
	authorUserId: string;
	source: AutomationPromptSource;
	contentHash: string;
	restoredFromVersionId: string | null;
	startedAt: Date;
	updatedAt: Date;
}

export interface RunRecord {
	id: string;
	automationId: string;
	automationName: string;
	ownerUserId: string;
	title: string;
	status: AutomationRunStatus;
	error: string | null;
	errorCode: AutomationRunErrorCode | null;
	createdAt: Date;
	scheduledFor: Date | null;
	dispatchedAt: Date | null;
	hostId: string | null;
	triggerKind: "schedule" | null;
	v2WorkspaceId: string | null;
	sessionKind: AutomationSessionKind | null;
	chatSessionId: string | null;
	terminalSessionId: string | null;
	/** Opaque position for the next page: created time and id of this run. */
	cursor: { createdAt: string; id: string };
}

export interface DueSchedule {
	triggerId: string;
	automationId: string;
	config: AutomationScheduleConfig;
	nextRunAt: number;
}

export interface RunStart {
	automationId: string;
	title: string;
	triggerId: string | null;
	scheduledFor: number | null;
	hostId: string | null;
	status: AutomationRunStatus;
	error?: string | null;
	errorCode?: AutomationRunErrorCode | null;
}

export interface RunSettlement {
	status: AutomationRunStatus;
	v2WorkspaceId?: string | null;
	sessionKind?: AutomationSessionKind | null;
	chatSessionId?: string | null;
	terminalSessionId?: string | null;
	error?: string | null;
	errorCode?: AutomationRunErrorCode | null;
	dispatchedAt?: number | null;
}

export interface RunQuery {
	automationId?: string;
	status?: "all" | "failed" | "missed";
	scope?: "all" | "mine";
	cursor?: { createdAt: string; id: string };
	limit: number;
}

export interface RunStats {
	succeeded: number;
	failed: number;
	missed: number;
	buckets: number[];
}

const NO_SCHEDULE: ScheduleSummary = {
	rrule: null,
	dtstart: null,
	timezone: null,
	nextRunAt: null,
};

const toDate = (ms: number | null): Date | null =>
	ms === null ? null : new Date(ms);

function toTriggerRecord(row: SelectAutomationTrigger): TriggerRecord {
	return {
		id: row.id,
		kind: "schedule",
		config: row.config,
		nextRunAt: toDate(row.nextRunAt),
	};
}

/** The schedule that fires next; one with no next run sorts last. */
export function summarizeSchedules(triggers: TriggerRecord[]): ScheduleSummary {
	if (triggers.length === 0) return NO_SCHEDULE;
	const soonest = triggers.reduce((best, candidate) => {
		if (!best.nextRunAt) return candidate;
		if (!candidate.nextRunAt) return best;
		return candidate.nextRunAt < best.nextRunAt ? candidate : best;
	});
	return {
		rrule: soonest.config.rrule,
		dtstart: new Date(soonest.config.dtstart),
		timezone: soonest.config.timezone,
		nextRunAt: soonest.nextRunAt,
	};
}

function recurrenceChanged(
	next: AutomationScheduleConfig,
	previous: AutomationScheduleConfig,
): boolean {
	return (
		next.rrule !== previous.rrule ||
		next.dtstart !== previous.dtstart ||
		next.timezone !== previous.timezone
	);
}

function assertUsableSchedule(config: AutomationScheduleConfig): void {
	if (config.kind !== "schedule") {
		throw new AutomationStoreError(
			"BAD_REQUEST",
			`${String(config.kind)} triggers are not available in Organon`,
		);
	}
	if (rruleProblem(config.rrule) === "unparseable") {
		throw new AutomationStoreError(
			"BAD_REQUEST",
			`Invalid schedule: ${config.rrule}`,
		);
	}
	if (Number.isNaN(Date.parse(config.dtstart))) {
		throw new AutomationStoreError(
			"BAD_REQUEST",
			`Invalid schedule start: ${config.dtstart}`,
		);
	}
	try {
		new Intl.DateTimeFormat(undefined, { timeZone: config.timezone });
	} catch {
		throw new AutomationStoreError(
			"BAD_REQUEST",
			`Invalid time zone: ${config.timezone}`,
		);
	}
}

export function computePromptHash(prompt: string): string {
	return createHash("sha256").update(prompt).digest("hex");
}

/** Automations, their schedules and prompt history in local.db (phase 2). */
export function createAutomationStore({
	db,
	tables,
	identity,
	now = Date.now,
	onRunsChanged = () => {},
}: {
	db: AutomationDb;
	tables: AutomationTables;
	identity: () => AutomationIdentity;
	now?: () => number;
	/** Called after a run is recorded or settled, so open windows refetch. */
	onRunsChanged?: () => void;
}) {
	const {
		automations,
		automationTriggers,
		automationRuns,
		automationPromptVersions,
	} = tables;
	type Tx = Pick<AutomationDb, "select" | "insert" | "update" | "delete">;

	const nextRunAtFor = (
		config: AutomationScheduleConfig,
		after: number = now(),
	): number | null => {
		try {
			return (
				nextOccurrenceAfter({
					rrule: config.rrule,
					dtstart: new Date(config.dtstart),
					timezone: config.timezone,
					after: new Date(after),
				})?.getTime() ?? null
			);
		} catch {
			// The scheduler skips a null next run, so a rule that cannot advance
			// stays saved but never fires.
			return null;
		}
	};

	const triggersOf = (tx: Tx, automationIds: string[]) => {
		if (automationIds.length === 0) return new Map<string, TriggerRecord[]>();
		const rows = tx
			.select()
			.from(automationTriggers)
			.where(inArray(automationTriggers.automationId, automationIds))
			.orderBy(automationTriggers.createdAt, automationTriggers.id)
			.all();
		const byAutomation = new Map<string, TriggerRecord[]>();
		for (const row of rows) {
			const list = byAutomation.get(row.automationId) ?? [];
			list.push(toTriggerRecord(row));
			byAutomation.set(row.automationId, list);
		}
		return byAutomation;
	};

	const toRecord = (
		row: SelectAutomation,
		triggers: TriggerRecord[],
	): AutomationRecord => ({
		...row,
		archivedAt: toDate(row.archivedAt),
		createdAt: new Date(row.createdAt),
		updatedAt: new Date(row.updatedAt),
		schedule: summarizeSchedules(triggers),
		triggers,
	});

	const findRow = (tx: Tx, id: string): SelectAutomation => {
		const row = tx
			.select()
			.from(automations)
			.where(eq(automations.id, id))
			.get();
		if (!row) {
			throw new AutomationStoreError("NOT_FOUND", "Automation not found");
		}
		return row;
	};

	const readRecord = (tx: Tx, id: string): AutomationRecord =>
		toRecord(findRow(tx, id), triggersOf(tx, [id]).get(id) ?? []);

	/** An existing group spelled another way is reused, so groups do not split by case. */
	const resolveGroup = (tx: Tx, group: string | null): string | null => {
		if (group === null) return null;
		const existing = tx
			.select({ group: automations.group })
			.from(automations)
			.where(sql`lower(${automations.group}) = lower(${group})`)
			.get();
		return existing?.group ?? group;
	};

	const recordPromptVersion = (
		tx: Tx,
		params: {
			automationId: string;
			content: string;
			source: AutomationPromptSource;
			restoredFromVersionId?: string | null;
		},
	): SelectAutomationPromptVersion | undefined => {
		const at = now();
		const insert = tx.insert(automationPromptVersions).values({
			automationId: params.automationId,
			authorUserId: identity().userId,
			windowBucket: Math.floor(at / PROMPT_VERSION_BUCKET_MS),
			content: params.content,
			contentHash: computePromptHash(params.content),
			source: params.source,
			restoredFromVersionId: params.restoredFromVersionId ?? null,
			startedAt: at,
			updatedAt: at,
		});
		if (params.source === "restore") return insert.returning().get();
		// Edits within one window fold into one version, as in the cloud.
		return insert
			.onConflictDoUpdate({
				target: [
					automationPromptVersions.automationId,
					automationPromptVersions.authorUserId,
					automationPromptVersions.windowBucket,
				],
				targetWhere: sql`source <> 'restore'`,
				set: {
					content: sql`excluded.content`,
					contentHash: sql`excluded.content_hash`,
					source: sql`excluded.source`,
					updatedAt: at,
				},
			})
			.returning()
			.get();
	};

	/** Replaces the schedule set in place: kept rows keep their next run unless the recurrence moved. */
	const saveTriggers = (
		tx: Tx,
		automationId: string,
		drafts: ScheduleDraft[],
	): void => {
		for (const draft of drafts) assertUsableSchedule(draft.config);
		const existing = new Map(
			tx
				.select()
				.from(automationTriggers)
				.where(eq(automationTriggers.automationId, automationId))
				.all()
				.map((row) => [row.id, row]),
		);
		const keptIds = new Set(
			drafts.flatMap((d) => (d.id && existing.has(d.id) ? [d.id] : [])),
		);
		const dropped = [...existing.keys()].filter((id) => !keptIds.has(id));
		if (dropped.length > 0) {
			tx.delete(automationTriggers)
				.where(inArray(automationTriggers.id, dropped))
				.run();
		}
		const at = now();
		for (const draft of drafts) {
			const previous = draft.id ? existing.get(draft.id) : undefined;
			if (previous) {
				tx.update(automationTriggers)
					.set({
						config: draft.config,
						nextRunAt: recurrenceChanged(draft.config, previous.config)
							? nextRunAtFor(draft.config)
							: previous.nextRunAt,
						updatedAt: at,
					})
					.where(eq(automationTriggers.id, previous.id))
					.run();
				continue;
			}
			tx.insert(automationTriggers)
				.values({
					automationId,
					kind: "schedule",
					config: draft.config,
					nextRunAt: nextRunAtFor(draft.config),
					createdAt: at,
					updatedAt: at,
				})
				.run();
		}
	};

	const deleteWithHistory = (tx: Tx, id: string): void => {
		tx.delete(automationTriggers)
			.where(eq(automationTriggers.automationId, id))
			.run();
		tx.delete(automationRuns).where(eq(automationRuns.automationId, id)).run();
		tx.delete(automationPromptVersions)
			.where(eq(automationPromptVersions.automationId, id))
			.run();
		tx.delete(automations).where(eq(automations.id, id)).run();
	};

	return {
		list(
			input: { name?: string; archived?: boolean } = {},
		): AutomationRecord[] {
			const needle = input.name?.toLowerCase();
			const rows = db
				.select()
				.from(automations)
				.where(
					input.archived
						? isNotNull(automations.archivedAt)
						: isNull(automations.archivedAt),
				)
				.orderBy(desc(automations.createdAt))
				.all()
				.filter((row) => !needle || row.name.toLowerCase().includes(needle));
			const triggers = triggersOf(
				db,
				rows.map((row) => row.id),
			);
			return rows.map((row) => toRecord(row, triggers.get(row.id) ?? []));
		},

		get(id: string): AutomationRecord {
			return readRecord(db, id);
		},

		create(input: CreateAutomationInput): AutomationRecord {
			return db.transaction((tx) => {
				const { organizationId, userId } = identity();
				const at = now();
				const row = tx
					.insert(automations)
					.values({
						organizationId,
						ownerUserId: userId,
						name: input.name,
						prompt: input.prompt,
						agent: input.agent,
						targetHostId: input.targetHostId ?? null,
						v2ProjectId: input.v2ProjectId ?? null,
						v2WorkspaceId: input.v2WorkspaceId ?? null,
						tags: input.tags ?? ["automation"],
						group: resolveGroup(tx, input.group ?? null),
						continueAgentSession: input.continueAgentSession ?? false,
						reuseWorkspace: input.reuseWorkspace ?? false,
						createdAt: at,
						updatedAt: at,
					})
					.returning()
					.get();
				saveTriggers(tx, row.id, input.triggers ?? []);
				// An untitled automation starts empty; an empty v1 would clutter the history.
				if (input.prompt.trim().length > 0) {
					recordPromptVersion(tx, {
						automationId: row.id,
						content: input.prompt,
						source: "human",
					});
				}
				return readRecord(tx, row.id);
			});
		},

		update(input: UpdateAutomationInput): AutomationRecord {
			return db.transaction((tx) => {
				const existing = findRow(tx, input.id);
				tx.update(automations)
					.set({
						...(input.name !== undefined && { name: input.name }),
						...(input.prompt !== undefined && { prompt: input.prompt }),
						...(input.agent !== undefined && { agent: input.agent }),
						...(input.targetHostId !== undefined && {
							targetHostId: input.targetHostId,
						}),
						...(input.v2ProjectId !== undefined && {
							v2ProjectId: input.v2ProjectId,
						}),
						...(input.v2WorkspaceId !== undefined && {
							v2WorkspaceId: input.v2WorkspaceId,
						}),
						...(input.tags !== undefined && { tags: input.tags }),
						...(input.group !== undefined && {
							group: resolveGroup(tx, input.group),
						}),
						...(input.continueAgentSession !== undefined && {
							continueAgentSession: input.continueAgentSession,
						}),
						...(input.reuseWorkspace !== undefined && {
							reuseWorkspace: input.reuseWorkspace,
						}),
						updatedAt: now(),
					})
					.where(eq(automations.id, input.id))
					.run();
				if (input.prompt !== undefined && input.prompt !== existing.prompt) {
					recordPromptVersion(tx, {
						automationId: input.id,
						content: input.prompt,
						source: "human",
					});
				}
				if (input.triggers) saveTriggers(tx, input.id, input.triggers);
				return readRecord(tx, input.id);
			});
		},

		getPrompt(id: string): string {
			return findRow(db, id).prompt;
		},

		setPrompt(
			id: string,
			prompt: string,
			source: AutomationPromptSource = "human",
		): AutomationRecord {
			return db.transaction((tx) => {
				const existing = findRow(tx, id);
				if (existing.prompt !== prompt) {
					tx.update(automations)
						.set({ prompt, updatedAt: now() })
						.where(eq(automations.id, id))
						.run();
					recordPromptVersion(tx, {
						automationId: id,
						content: prompt,
						source,
					});
				}
				return readRecord(tx, id);
			});
		},

		setGroup(
			id: string,
			group: string | null,
		): { id: string; group: string | null } {
			return db.transaction((tx) => {
				findRow(tx, id);
				const resolved = resolveGroup(tx, group);
				tx.update(automations)
					.set({ group: resolved, updatedAt: now() })
					.where(eq(automations.id, id))
					.run();
				return { id, group: resolved };
			});
		},

		/** Resuming recomputes every next run from now, so a paused backlog does not fire. */
		setEnabled(id: string, enabled: boolean): AutomationRecord {
			return db.transaction((tx) => {
				const existing = findRow(tx, id);
				if (enabled && existing.archivedAt !== null) {
					throw new AutomationStoreError(
						"PRECONDITION_FAILED",
						"This automation is archived. Restore it first.",
					);
				}
				tx.update(automations)
					.set({ enabled, updatedAt: now() })
					.where(eq(automations.id, id))
					.run();
				if (enabled && !existing.enabled) {
					for (const row of tx
						.select()
						.from(automationTriggers)
						.where(eq(automationTriggers.automationId, id))
						.all()) {
						tx.update(automationTriggers)
							.set({ nextRunAt: nextRunAtFor(row.config), updatedAt: now() })
							.where(eq(automationTriggers.id, row.id))
							.run();
					}
				}
				return readRecord(tx, id);
			});
		},

		/** Archived automations stop firing and leave the list; unarchive restores them paused. */
		archive(id: string): void {
			findRow(db, id);
			db.update(automations)
				.set({ archivedAt: now(), enabled: false, updatedAt: now() })
				.where(and(eq(automations.id, id), isNull(automations.archivedAt)))
				.run();
		},

		unarchive(id: string): void {
			findRow(db, id);
			db.update(automations)
				.set({ archivedAt: null, updatedAt: now() })
				.where(eq(automations.id, id))
				.run();
		},

		/** Deletes an archived automation with its schedules, runs and prompt history. */
		deleteArchived(id: string): void {
			db.transaction((tx) => {
				if (findRow(tx, id).archivedAt === null) {
					throw new AutomationStoreError(
						"PRECONDITION_FAILED",
						"Archive this automation before you delete it.",
					);
				}
				deleteWithHistory(tx, id);
			});
		},

		listVersions(automationId: string, limit = 100): PromptVersionRecord[] {
			findRow(db, automationId);
			return db
				.select({
					id: automationPromptVersions.id,
					automationId: automationPromptVersions.automationId,
					authorUserId: automationPromptVersions.authorUserId,
					source: automationPromptVersions.source,
					contentHash: automationPromptVersions.contentHash,
					restoredFromVersionId: automationPromptVersions.restoredFromVersionId,
					startedAt: automationPromptVersions.startedAt,
					updatedAt: automationPromptVersions.updatedAt,
				})
				.from(automationPromptVersions)
				.where(eq(automationPromptVersions.automationId, automationId))
				.orderBy(
					desc(automationPromptVersions.updatedAt),
					desc(automationPromptVersions.startedAt),
				)
				.limit(limit)
				.all()
				.map((row) => ({
					...row,
					startedAt: new Date(row.startedAt),
					updatedAt: new Date(row.updatedAt),
				}));
		},

		getVersionContent(versionId: string): {
			id: string;
			automationId: string;
			content: string;
		} {
			const row = db
				.select({
					id: automationPromptVersions.id,
					automationId: automationPromptVersions.automationId,
					content: automationPromptVersions.content,
				})
				.from(automationPromptVersions)
				.where(eq(automationPromptVersions.id, versionId))
				.get();
			if (!row) {
				throw new AutomationStoreError("NOT_FOUND", "Version not found");
			}
			return row;
		},

		/** Puts an old prompt back and records the restore as its own version. */
		restoreVersion(versionId: string): PromptVersionRecord {
			return db.transaction((tx) => {
				const version = tx
					.select()
					.from(automationPromptVersions)
					.where(eq(automationPromptVersions.id, versionId))
					.get();
				if (!version) {
					throw new AutomationStoreError("NOT_FOUND", "Version not found");
				}
				tx.update(automations)
					.set({ prompt: version.content, updatedAt: now() })
					.where(eq(automations.id, version.automationId))
					.run();
				const restored = recordPromptVersion(tx, {
					automationId: version.automationId,
					content: version.content,
					source: "restore",
					restoredFromVersionId: version.id,
				});
				if (!restored) {
					throw new AutomationStoreError("NOT_FOUND", "Version not found");
				}
				return {
					id: restored.id,
					automationId: restored.automationId,
					authorUserId: restored.authorUserId,
					source: restored.source,
					contentHash: restored.contentHash,
					restoredFromVersionId: restored.restoredFromVersionId,
					startedAt: new Date(restored.startedAt),
					updatedAt: new Date(restored.updatedAt),
				};
			});
		},
		/** Schedules due by `at`, of automations that are enabled and not archived. */
		dueSchedules(at: number): DueSchedule[] {
			return db
				.select({
					triggerId: automationTriggers.id,
					automationId: automationTriggers.automationId,
					config: automationTriggers.config,
					nextRunAt: automationTriggers.nextRunAt,
				})
				.from(automationTriggers)
				.innerJoin(
					automations,
					eq(automations.id, automationTriggers.automationId),
				)
				.where(
					and(
						isNotNull(automationTriggers.nextRunAt),
						lte(automationTriggers.nextRunAt, at),
						eq(automations.enabled, true),
						isNull(automations.archivedAt),
					),
				)
				.orderBy(automationTriggers.nextRunAt)
				.all()
				.flatMap((row) =>
					row.nextRunAt === null ? [] : [{ ...row, nextRunAt: row.nextRunAt }],
				);
		},

		/** The first occurrence of `config` after `after`, or null when the rule is spent. */
		nextRunAfter(
			config: AutomationScheduleConfig,
			after: number,
		): number | null {
			return nextRunAtFor(config, after);
		},

		advanceSchedule(triggerId: string, nextRunAt: number | null): void {
			db.update(automationTriggers)
				.set({ nextRunAt, updatedAt: now() })
				.where(eq(automationTriggers.id, triggerId))
				.run();
		},

		/** Records a run; null when a run for that automation and time already exists. */
		startRun(run: RunStart): { id: string } | null {
			const started =
				db
					.insert(automationRuns)
					.values({
						...run,
						error: run.error ?? null,
						errorCode: run.errorCode ?? null,
						createdAt: now(),
					})
					.onConflictDoNothing()
					.returning({ id: automationRuns.id })
					.get() ?? null;
			if (started) onRunsChanged();
			return started;
		},

		finishRun(runId: string, settlement: RunSettlement): void {
			db.update(automationRuns)
				.set(settlement)
				.where(eq(automationRuns.id, runId))
				.run();
			onRunsChanged();
		},

		/** The agent session the last dispatched run left in `workspaceId`, to continue it. */
		previousSession(
			automationId: string,
			workspaceId: string,
		):
			| { chatSessionId: string | null; terminalSessionId: string | null }
			| undefined {
			return db
				.select({
					chatSessionId: automationRuns.chatSessionId,
					terminalSessionId: automationRuns.terminalSessionId,
				})
				.from(automationRuns)
				.where(
					and(
						eq(automationRuns.automationId, automationId),
						eq(automationRuns.v2WorkspaceId, workspaceId),
						eq(automationRuns.status, "dispatched"),
					),
				)
				.orderBy(desc(automationRuns.createdAt))
				.get();
		},

		setPinnedWorkspace(automationId: string, workspaceId: string | null): void {
			db.update(automations)
				.set({ v2WorkspaceId: workspaceId, updatedAt: now() })
				.where(eq(automations.id, automationId))
				.run();
		},

		/** Runs newest first. Without an automation id, archived automations are left out. */
		listRuns(query: RunQuery): RunRecord[] {
			const { userId } = identity();
			const cursorAt = query.cursor ? Number(query.cursor.createdAt) : null;
			return db
				.select({
					id: automationRuns.id,
					automationId: automationRuns.automationId,
					automationName: automations.name,
					ownerUserId: automations.ownerUserId,
					title: automationRuns.title,
					status: automationRuns.status,
					error: automationRuns.error,
					errorCode: automationRuns.errorCode,
					createdAt: automationRuns.createdAt,
					scheduledFor: automationRuns.scheduledFor,
					dispatchedAt: automationRuns.dispatchedAt,
					hostId: automationRuns.hostId,
					triggerKind: automationTriggers.kind,
					v2WorkspaceId: automationRuns.v2WorkspaceId,
					sessionKind: automationRuns.sessionKind,
					chatSessionId: automationRuns.chatSessionId,
					terminalSessionId: automationRuns.terminalSessionId,
				})
				.from(automationRuns)
				.innerJoin(automations, eq(automations.id, automationRuns.automationId))
				.leftJoin(
					automationTriggers,
					eq(automationTriggers.id, automationRuns.triggerId),
				)
				.where(
					and(
						query.automationId
							? eq(automationRuns.automationId, query.automationId)
							: isNull(automations.archivedAt),
						query.status === "failed"
							? inArray(automationRuns.status, FAILED_STATUSES)
							: query.status === "missed"
								? inArray(automationRuns.status, MISSED_STATUSES)
								: undefined,
						query.scope === "mine"
							? eq(automations.ownerUserId, userId)
							: undefined,
						query.cursor && cursorAt !== null && !Number.isNaN(cursorAt)
							? sql`(${automationRuns.createdAt}, ${automationRuns.id}) < (${cursorAt}, ${query.cursor.id})`
							: undefined,
					),
				)
				.orderBy(desc(automationRuns.createdAt), desc(automationRuns.id))
				.limit(query.limit)
				.all()
				.map((row) => ({
					...row,
					createdAt: new Date(row.createdAt),
					scheduledFor: toDate(row.scheduledFor),
					dispatchedAt: toDate(row.dispatchedAt),
					cursor: { createdAt: String(row.createdAt), id: row.id },
				}));
		},

		/** The newest run of each automation. */
		latestRuns() {
			const rows = db
				.select({
					automationId: automationRuns.automationId,
					status: automationRuns.status,
					createdAt: automationRuns.createdAt,
					v2WorkspaceId: automationRuns.v2WorkspaceId,
					sessionKind: automationRuns.sessionKind,
					chatSessionId: automationRuns.chatSessionId,
					terminalSessionId: automationRuns.terminalSessionId,
					ownerUserId: automations.ownerUserId,
				})
				.from(automationRuns)
				.innerJoin(automations, eq(automations.id, automationRuns.automationId))
				.where(
					sql`${automationRuns.createdAt} = (select max(latest.created_at) from automation_runs latest where latest.automation_id = ${automationRuns.automationId})`,
				)
				.orderBy(desc(automationRuns.id))
				.all();
			const seen = new Set<string>();
			return rows
				.filter((row) => {
					if (seen.has(row.automationId)) return false;
					seen.add(row.automationId);
					return true;
				})
				.map((row) => ({ ...row, createdAt: new Date(row.createdAt) }));
		},

		/** Run totals for the last 7 days and 28 six-hour buckets, archived automations left out. */
		runStats(): RunStats {
			const baseBucket =
				Math.floor(now() / STATS_BUCKET_MS) - (STATS_BUCKET_COUNT - 1);
			const rows = db
				.select({
					bucket: sql<number>`cast(${automationRuns.createdAt} / ${STATS_BUCKET_MS} as integer)`,
					status: automationRuns.status,
					count: sql<number>`count(*)`,
				})
				.from(automationRuns)
				.innerJoin(automations, eq(automations.id, automationRuns.automationId))
				.where(
					and(
						gte(automationRuns.createdAt, baseBucket * STATS_BUCKET_MS),
						isNull(automations.archivedAt),
					),
				)
				.groupBy(sql`1`, automationRuns.status)
				.all();
			const stats: RunStats = {
				succeeded: 0,
				failed: 0,
				missed: 0,
				buckets: Array(STATS_BUCKET_COUNT).fill(0),
			};
			for (const row of rows) {
				if (row.status === "dispatched") stats.succeeded += row.count;
				else if (FAILED_STATUSES.includes(row.status))
					stats.failed += row.count;
				else if (MISSED_STATUSES.includes(row.status))
					stats.missed += row.count;
				const index = row.bucket - baseBucket;
				if (index >= 0 && index < STATS_BUCKET_COUNT) {
					stats.buckets[index] = (stats.buckets[index] ?? 0) + row.count;
				}
			}
			return stats;
		},
	};
}

export type AutomationStore = ReturnType<typeof createAutomationStore>;
