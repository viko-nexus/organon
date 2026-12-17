import type { LearnedSkill } from "@organon/chat/protocol";
import { z } from "zod";
import { protectedProcedure, queryProcedure, router } from "../../index";
import { needsRustHost } from "../agent-profiles";

const mode = z.enum(["automatic", "ask", "off"]);
export type SkillLearningMode = z.infer<typeof mode>;

// Answered by the Rust host (app-rs skill_learning.rs), as agentProfiles.
export const skillLearningRouter = router({
	get: queryProcedure.query((): { mode: SkillLearningMode } => needsRustHost()),
	set: protectedProcedure
		.input(z.object({ mode }))
		.mutation((): { mode: SkillLearningMode } => needsRustHost()),
	/** Saves the skill that the notice `itemId` offers. */
	save: protectedProcedure
		.input(z.object({ sessionId: z.string(), itemId: z.string() }))
		.mutation((): LearnedSkill => needsRustHost()),
});
