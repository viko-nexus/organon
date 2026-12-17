import { TRPCError } from "@trpc/server";
import { z } from "zod";
import { protectedProcedure, queryProcedure, router } from "../../index";

// The Rust host answers these from the agent_profiles table (app-rs agent_profiles.rs,
// D-94). This router only declares them for the typed client; a call reaches it when the
// Rust host is off or handed the call on (no database, or input it could not read).
export function needsRustHost(): never {
	throw new TRPCError({
		code: "NOT_IMPLEMENTED",
		message: "Agents are kept by the Rust host, which did not take this call.",
	});
}

const id = z.string().regex(/^[a-z0-9-]{1,64}$/);
const reference = z.string().min(1).max(200);

const backupModelsSchema = z
	.object({
		automatic: z.boolean(),
		order: z
			.array(
				z.object({
					provider: reference,
					model: reference,
					providerAccountId: reference.nullable().optional(),
					reasoningEffort: reference.nullable().optional(),
				}),
			)
			.max(8),
	})
	.nullable();

const rule = z
	.string()
	.max(500)
	.refine((text) => text.trim().length > 0);

/** Claude Code permission rules: what the agent asks for first, and what it may never do. */
const rulesSchema = z
	.object({ ask: z.array(rule).max(100), deny: z.array(rule).max(100) })
	.nullable();

// OpenBot's limits: name 80, title 120, description 2,000, instructions 32,000.
const profileFields = {
	name: z
		.string()
		.max(80)
		.refine((name) => name.trim().length > 0),
	title: z.string().max(120),
	description: z.string().max(2_000),
	instructions: z.string().max(32_000),
	rules: rulesSchema,
	provider: reference.nullable(),
	model: reference.nullable(),
	reasoningEffort: reference.nullable(),
	providerAccountId: reference.nullable(),
	backupModels: backupModelsSchema,
	access: z.enum(["full", "workspace"]),
	busyMessageMode: z.enum(["steer", "queue"]),
};

export interface AgentProfile {
	id: string;
	name: string;
	title: string;
	description: string;
	instructions: string;
	rules: z.infer<typeof rulesSchema>;
	provider: string | null;
	model: string | null;
	reasoningEffort: string | null;
	providerAccountId: string | null;
	backupModels: z.infer<typeof backupModelsSchema>;
	access: "full" | "workspace";
	busyMessageMode: "steer" | "queue";
	createdAt: number;
	updatedAt: number;
}

export const skillSlug = z
	.string()
	.max(64)
	.regex(/^[a-z0-9]+(-[a-z0-9]+)*$/);

/** The skills an agent has of its own, in `~/.organon/agents/<id>/`. */
export interface AgentSkills {
	skills: {
		slug: string;
		enabled: boolean;
		/** `modified`: changed since it was installed. `own`: not installed by Organon. */
		state: "installed" | "modified" | "needs-repair" | "own";
		/** The library's revision it is a copy of; null when it is none of them. */
		revision: number | null;
		description: string | null;
		/** What is wrong with its SKILL.md. */
		problem: string | null;
	}[];
	limit: number;
}

export const agentProfilesRouter = router({
	list: queryProcedure.query((): { agents: AgentProfile[]; broken: string[] } =>
		needsRustHost(),
	),
	get: queryProcedure
		.input(z.object({ id }))
		.query((): AgentProfile => needsRustHost()),
	create: protectedProcedure
		.input(z.object(profileFields).partial().required({ name: true }))
		.mutation((): AgentProfile => needsRustHost()),
	update: protectedProcedure
		.input(z.object(profileFields).partial().extend({ id }))
		.mutation((): AgentProfile => needsRustHost()),
	delete: protectedProcedure
		.input(z.object({ id }))
		.mutation((): { id: string } => needsRustHost()),
	listSkills: queryProcedure
		.input(z.object({ id }))
		.query((): AgentSkills => needsRustHost()),
	/** Copies the skill in a folder of this Mac; the one of that name is updated. */
	installSkill: protectedProcedure
		.input(
			z.object({
				id,
				path: z.string().min(1),
				replaceModified: z.boolean().optional(),
			}),
		)
		.mutation((): AgentSkills => needsRustHost()),
	setSkillEnabled: protectedProcedure
		.input(z.object({ id, slug: skillSlug, enabled: z.boolean() }))
		.mutation((): AgentSkills => needsRustHost()),
	removeSkill: protectedProcedure
		.input(
			z.object({
				id,
				slug: skillSlug,
				/** Which one: the list can have a name both on and off. */
				enabled: z.boolean(),
				removeModified: z.boolean().optional(),
			}),
		)
		.mutation((): AgentSkills => needsRustHost()),
	seedDefault: protectedProcedure
		.input(z.object({ backupModels: backupModelsSchema }))
		.mutation((): AgentProfile => needsRustHost()),
});
