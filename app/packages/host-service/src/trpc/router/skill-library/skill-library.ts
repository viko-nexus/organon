import { z } from "zod";
import { protectedProcedure, queryProcedure, router } from "../../index";
import { needsRustHost, skillSlug as slug } from "../agent-profiles";

/** A skill kept on this Mac for any agent. `path` is its folder, for `installSkill`. */
export interface LibrarySkill {
	slug: string;
	revision: number;
	path: string;
	description: string | null;
	/** What is wrong with its SKILL.md. */
	problem: string | null;
}

export interface SkillRevision {
	slug: string;
	revision: number;
	path: string;
	description: string;
	instructions: string;
	files: string[];
	/** What is wrong with it on disk; then its texts are empty. */
	problem: string | null;
	/** Newest first. */
	revisions: { revision: number; savedAt: number | null }[];
}

const revision = z.number().int().positive();
/** The revision the writer started from; 0 for a new skill. */
const expectedRevision = z.number().int().nonnegative();

// Answered by the Rust host (app-rs skill_library.rs), as agentProfiles.
export const skillLibraryRouter = router({
	list: queryProcedure.query((): { skills: LibrarySkill[] } => needsRustHost()),
	get: queryProcedure
		.input(z.object({ slug, revision: revision.optional() }))
		.query((): SkillRevision => needsRustHost()),
	/** Saves the text of SKILL.md; the skill's other files stay as they are. */
	write: protectedProcedure
		.input(
			z.object({
				slug,
				description: z.string(),
				instructions: z.string(),
				expectedRevision,
			}),
		)
		.mutation((): SkillRevision => needsRustHost()),
	saveFolder: protectedProcedure
		.input(z.object({ path: z.string().min(1), expectedRevision }))
		.mutation((): SkillRevision => needsRustHost()),
	remove: protectedProcedure
		.input(z.object({ slug }))
		.mutation((): { skills: LibrarySkill[] } => needsRustHost()),
});
