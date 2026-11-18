import { automationGroupInputSchema } from "@organon/shared/automation-group";
import { draftTriggerSchema } from "@organon/shared/automation-triggers";
import {
	describeSchedule,
	nextOccurrences,
	parseRrule,
} from "@organon/shared/rrule";
import { workspaceTagsInputSchema } from "@organon/shared/workspace-tags";
import { TRPCError } from "@trpc/server";
import { z } from "zod";
import type { LocalProcedure } from "../local-api/procedures";
import {
	type AutomationRecord,
	type AutomationStore,
	AutomationStoreError,
	type ScheduleDraft,
} from "./automation-store";
import type { AutomationDispatcher } from "./dispatcher";

const id = z.string().min(1);
const iana = z
	.string()
	.min(1)
	.refine((timezone) => {
		try {
			new Intl.DateTimeFormat(undefined, { timeZone: timezone });
			return true;
		} catch {
			return false;
		}
	}, "Invalid IANA timezone name");
const rruleBody = z.string().min(1).max(500);
const triggers = z.array(draftTriggerSchema).max(25).optional();

// Same fields as the cloud router's input. The cloud-only ones are accepted
// so older forms still save, and ignored.
const automationFields = {
	name: z.string().min(1).max(200),
	prompt: z.string().max(100_000),
	agent: z.string().min(1).max(200),
	targetHostId: z.string().min(1).nullish(),
	v2ProjectId: id.nullish(),
	v2WorkspaceId: id.nullish(),
	cloudWorkspaceId: id.nullish(),
	environmentId: id.nullish(),
	tags: workspaceTagsInputSchema.optional(),
	group: automationGroupInputSchema.optional(),
	continueAgentSession: z.boolean().optional(),
	reuseWorkspace: z.boolean().optional(),
	machineSize: z.string().nullish(),
	rrule: rruleBody.optional(),
	dtstart: z.coerce.date().optional(),
	timezone: iana.optional(),
	triggers,
};

const createSchema = z
	.object(automationFields)
	.refine((v) => v.triggers !== undefined || v.rrule !== undefined, {
		message: "Provide either a trigger set or a schedule",
		path: ["triggers"],
	})
	.refine((v) => v.rrule === undefined || v.timezone !== undefined, {
		message: "A schedule needs a timezone",
		path: ["timezone"],
	});

const updateSchema = z.object(automationFields).partial().extend({ id });

const byId = z.object({ id });

const listRunsSchema = z.object({
	automationId: id,
	limit: z.number().int().min(1).max(100).default(20),
});

const listOrgRunsSchema = z.object({
	limit: z.number().int().min(1).max(100).default(50),
	automationId: id.optional(),
	cursor: z.object({ createdAt: z.string().min(1), id }).optional(),
	status: z.enum(["all", "failed", "missed"]).default("all"),
	scope: z.enum(["all", "mine"]).default("all"),
});

function parse<T>(schema: z.ZodType<T>, input: unknown): T {
	const result = schema.safeParse(input);
	if (!result.success) {
		throw new TRPCError({
			code: "BAD_REQUEST",
			message: result.error.issues[0]?.message ?? "Invalid input",
			cause: result.error,
		});
	}
	return result.data;
}

function rethrow(error: unknown): never {
	if (error instanceof AutomationStoreError) {
		throw new TRPCError({ code: error.code, message: error.message });
	}
	throw error;
}

function scheduleText(rrule: string | null): string {
	if (!rrule) return "";
	try {
		return describeSchedule(rrule);
	} catch {
		return rrule;
	}
}

function floorToMinute(date: Date): Date {
	return new Date(Math.floor(date.getTime() / 60_000) * 60_000);
}

function scheduleDrafts(
	input: {
		rrule?: string;
		dtstart?: Date;
		timezone?: string;
		triggers?: z.infer<typeof draftTriggerSchema>[];
	},
	keepId: string | undefined,
	now: Date,
): ScheduleDraft[] | undefined {
	if (input.triggers) {
		return input.triggers.map((trigger) => ({
			id: trigger.id,
			config: trigger.config as ScheduleDraft["config"],
		}));
	}
	if (input.rrule === undefined) return undefined;
	return [
		{
			id: keepId,
			config: {
				kind: "schedule",
				rrule: input.rrule,
				// Without a start, runs would inherit the seconds of the moment it was saved.
				dtstart: (input.dtstart ?? floorToMinute(now)).toISOString(),
				timezone: input.timezone ?? "UTC",
			},
		},
	];
}

/** The automation as the cloud API returned it, prompt omitted. */
function toBase(record: AutomationRecord) {
	return {
		id: record.id,
		organizationId: record.organizationId,
		ownerUserId: record.ownerUserId,
		name: record.name,
		agent: record.agent,
		targetHostId: record.targetHostId,
		v2ProjectId: record.v2ProjectId,
		v2WorkspaceId: record.v2WorkspaceId,
		cloudWorkspaceId: null,
		environmentId: null,
		tags: record.tags,
		group: record.group,
		continueAgentSession: record.continueAgentSession,
		reuseWorkspace: record.reuseWorkspace,
		machineSize: null,
		enabled: record.enabled,
		archivedAt: record.archivedAt,
		createdAt: record.createdAt,
		updatedAt: record.updatedAt,
	};
}

function withSchedule(record: AutomationRecord) {
	return {
		...toBase(record),
		...record.schedule,
		triggerCount: record.triggers.length,
		scheduleText: scheduleText(record.schedule.rrule),
	};
}

function withPrompt(record: AutomationRecord) {
	return { ...withSchedule(record), prompt: record.prompt };
}

/**
 * The `automation.*` procedures the Automations screens call, answered from
 * local.db. `runNow` needs the dispatcher; event-trigger procedures stay
 * unknown.
 */
export function createAutomationProcedures(
	store: AutomationStore,
	{
		userName,
		dispatcher,
		now = () => new Date(),
	}: {
		userName: () => string;
		dispatcher?: AutomationDispatcher;
		now?: () => Date;
	},
): Record<string, LocalProcedure> {
	const query = (resolve: (input: unknown) => unknown): LocalProcedure => ({
		type: "query",
		resolve: (input) => {
			try {
				const result = resolve(input);
				return result instanceof Promise ? result.catch(rethrow) : result;
			} catch (error) {
				rethrow(error);
			}
		},
	});
	const mutation = (resolve: (input: unknown) => unknown): LocalProcedure => ({
		type: "mutation",
		resolve: query(resolve).resolve,
	});
	const ok = { ok: true };

	return {
		"automation.list": query((input) => {
			const filter = parse(
				z
					.object({
						name: z.string().trim().min(1).optional(),
						archived: z.boolean().optional(),
					})
					.nullish(),
				input,
			);
			return store.list(filter ?? {}).map(withSchedule);
		}),
		"automation.get": query((input) => {
			const record = store.get(parse(byId, input).id);
			return {
				...withSchedule(record),
				triggers: record.triggers.map((trigger) => ({
					...trigger,
					connectionId: null,
					secretPrefix: null,
					secretRotatedAt: null,
				})),
			};
		}),
		"automation.getPrompt": query((input) => {
			const { id: automationId } = parse(byId, input);
			return { id: automationId, prompt: store.getPrompt(automationId) };
		}),
		"automation.create": mutation((input) => {
			const data = parse(createSchema, input);
			return withPrompt(
				store.create({
					name: data.name,
					prompt: data.prompt,
					agent: data.agent,
					targetHostId: data.targetHostId,
					v2ProjectId: data.v2ProjectId,
					v2WorkspaceId: data.v2WorkspaceId,
					tags: data.tags,
					group: data.group,
					continueAgentSession: data.continueAgentSession,
					reuseWorkspace: data.reuseWorkspace,
					triggers: scheduleDrafts(data, undefined, now()) ?? [],
				}),
			);
		}),
		"automation.update": mutation((input) => {
			const data = parse(updateSchema, input);
			const keepId =
				data.rrule !== undefined && !data.triggers
					? store.get(data.id).triggers[0]?.id
					: undefined;
			return withPrompt(
				store.update({
					id: data.id,
					name: data.name,
					prompt: data.prompt,
					agent: data.agent,
					targetHostId: data.targetHostId,
					v2ProjectId: data.v2ProjectId,
					v2WorkspaceId: data.v2WorkspaceId,
					tags: data.tags,
					group: data.group,
					continueAgentSession: data.continueAgentSession,
					reuseWorkspace: data.reuseWorkspace,
					triggers: scheduleDrafts(data, keepId, now()),
				}),
			);
		}),
		"automation.setPrompt": mutation((input) => {
			const data = parse(
				z.object({ id, prompt: z.string().max(100_000) }),
				input,
			);
			return withPrompt(store.setPrompt(data.id, data.prompt));
		}),
		"automation.setGroup": mutation((input) => {
			const data = parse(
				z.object({ id, group: automationGroupInputSchema }),
				input,
			);
			return store.setGroup(data.id, data.group);
		}),
		"automation.setEnabled": mutation((input) => {
			const data = parse(z.object({ id, enabled: z.boolean() }), input);
			return withPrompt(store.setEnabled(data.id, data.enabled));
		}),
		// Released clients call `delete` to archive, as in the cloud.
		"automation.delete": mutation((input) => {
			store.archive(parse(byId, input).id);
			return ok;
		}),
		"automation.archive": mutation((input) => {
			store.archive(parse(byId, input).id);
			return ok;
		}),
		"automation.unarchive": mutation((input) => {
			store.unarchive(parse(byId, input).id);
			return ok;
		}),
		"automation.deleteArchived": mutation((input) => {
			store.deleteArchived(parse(byId, input).id);
			return ok;
		}),
		...(dispatcher && {
			"automation.runNow": mutation(async (input) => {
				const automation = store.get(parse(byId, input).id);
				if (automation.archivedAt !== null) {
					throw new TRPCError({
						code: "PRECONDITION_FAILED",
						message: "This automation is archived. Restore it first.",
					});
				}
				if (automation.prompt.trim().length === 0) {
					throw new TRPCError({
						code: "PRECONDITION_FAILED",
						message: "Automation has no instructions",
						cause: { automationErrorCode: "no_instructions" },
					});
				}
				const outcome = await dispatcher.dispatch(automation, {
					triggerId: null,
					scheduledFor: now(),
				});
				if (outcome.status === "conflict") {
					throw new TRPCError({
						code: "CONFLICT",
						message: "A run for this automation is already in progress.",
					});
				}
				if (outcome.status !== "dispatched") {
					throw new TRPCError({
						code:
							outcome.status === "skipped_offline"
								? "PRECONDITION_FAILED"
								: "INTERNAL_SERVER_ERROR",
						message: outcome.error,
						...(outcome.errorCode && {
							cause: { automationErrorCode: outcome.errorCode },
						}),
					});
				}
				return { automationId: automation.id, runId: outcome.runId };
			}),
		}),
		"automation.listRuns": query((input) => {
			const data = parse(listRunsSchema, input);
			store.get(data.automationId);
			return store
				.listRuns({ automationId: data.automationId, limit: data.limit })
				.map(({ cursor: _cursor, ...run }) => ({
					...run,
					cloudWorkspaceId: null,
					eventId: null,
				}));
		}),
		"automation.listOrgRuns": query((input) => {
			const data = parse(listOrgRunsSchema, input);
			const rows = store.listRuns({ ...data, limit: data.limit + 1 });
			const hasMore = rows.length > data.limit;
			const page = hasMore ? rows.slice(0, data.limit) : rows;
			const last = page.at(-1);
			return {
				runs: page.map(({ cursor: _cursor, ...run }) => ({
					...run,
					cloudWorkspaceId: null,
					hasPayload: false,
					canRetry:
						(run.status === "dispatch_failed" ||
							run.status === "skipped_offline") &&
						run.scheduledFor !== null,
				})),
				nextCursor: hasMore && last ? last.cursor : null,
			};
		}),
		"automation.latestRuns": query(() =>
			store.latestRuns().map((run) => ({ ...run, cloudWorkspaceId: null })),
		),
		"automation.orgRunStats": query(() => store.runStats()),
		"automation.validateRrule": mutation((input) => {
			const data = parse(
				z.object({
					rrule: rruleBody,
					timezone: iana,
					dtstart: z.coerce.date().optional(),
				}),
				input,
			);
			const dtstart = data.dtstart ?? floorToMinute(now());
			let nextRunAt: Date;
			try {
				({ nextRunAt } = parseRrule({
					rrule: data.rrule,
					dtstart,
					timezone: data.timezone,
					after: now(),
				}));
			} catch (error) {
				throw new TRPCError({
					code: "BAD_REQUEST",
					message: error instanceof Error ? error.message : "Invalid schedule",
				});
			}
			return {
				rrule: data.rrule,
				dtstart,
				timezone: data.timezone,
				scheduleText: describeSchedule(data.rrule),
				nextRunAt,
				nextRuns: nextOccurrences({
					rrule: data.rrule,
					dtstart,
					timezone: data.timezone,
					count: 5,
					after: now(),
				}),
			};
		}),
		"automation.versions.list": query((input) => {
			const data = parse(
				z.object({
					automationId: id,
					limit: z.number().int().min(1).max(200).default(100),
				}),
				input,
			);
			return store
				.listVersions(data.automationId, data.limit)
				.map((version) => ({
					...version,
					authorName: userName(),
					authorImage: null,
				}));
		}),
		"automation.versions.getContent": query((input) =>
			store.getVersionContent(
				parse(z.object({ versionId: id }), input).versionId,
			),
		),
		"automation.versions.restore": mutation((input) =>
			store.restoreVersion(parse(z.object({ versionId: id }), input).versionId),
		),
	};
}
