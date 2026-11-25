import { z } from "zod";
import { protectedProcedure, router } from "../../index";
import { resolveNonInteractiveCommand } from "../workspace-creation/utils/ai-workspace-names";
import { runHeadlessAgent } from "../workspace-creation/utils/headless-agent";
import { buildSuggestionPrompt, parseSuggestion } from "./suggestion";

const SUGGESTION_TIMEOUT_MS = 30_000;

/**
 * A chat's likely next prompt, shown greyed out in the composer (D-71). It
 * runs the chat's own agent CLI headless, with its small model where it has
 * one, so every provider with a headless mode gets it.
 */
export const promptSuggestionsRouter = router({
	next: protectedProcedure
		.input(
			z.object({
				/** The chat's agent: a preset id or an agent config id. */
				agent: z.string().min(1).max(200),
				userMessage: z.string().max(100_000),
				agentMessage: z.string().max(1_000_000),
			}),
		)
		.mutation(async ({ ctx, input, signal }) => {
			const command = resolveNonInteractiveCommand(ctx.db, input.agent);
			if (!command || !input.agentMessage.trim()) return { suggestion: null };
			const output = await runHeadlessAgent(
				command,
				buildSuggestionPrompt(input),
				{ signal, label: "promptSuggestion", timeoutMs: SUGGESTION_TIMEOUT_MS },
			);
			return { suggestion: output === null ? null : parseSuggestion(output) };
		}),
});
