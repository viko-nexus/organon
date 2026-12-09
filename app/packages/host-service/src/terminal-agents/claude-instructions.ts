import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { resolveAppHomeDir } from "@organon/agent-setup/paths";
import { eq } from "drizzle-orm";
import { z } from "zod";
import type { HostDb } from "../db";
import { hostSettings } from "../db/schema";
import { protectedProcedure, router } from "../trpc/index";

const HOST_SETTINGS_ID = 1;
const FILE_NAME = "claude-instructions.md";

/** The owner's rules for how Claude answers, chosen on 2026-11-21. */
export const DEFAULT_CLAUDE_INSTRUCTIONS = [
	"Answer in short sentences.",
	"Start with a one-line overview of the situation, then give your recommendation.",
	"Back every claim with a fact you checked in this session: a file and line, command output, or a source link, and say plainly when something is unverified.",
	"Never over-promise: do not say something works, is fixed or is done unless you verified it, and state limits and risks.",
].join(" ");

/** The text added to Claude sessions Organon starts; "" when the owner cleared it. */
export function getClaudeInstructions(db: HostDb): string {
	const row = db
		.select({ text: hostSettings.claudeInstructions })
		.from(hostSettings)
		.where(eq(hostSettings.id, HOST_SETTINGS_ID))
		.get();
	return (row?.text ?? DEFAULT_CLAUDE_INSTRUCTIONS).trim();
}

/** Next to this host's `host.db`, like its attachments. */
function instructionsDir(): string {
	const base = process.env.HOST_MANIFEST_DIR?.trim();
	return base && base.length > 0
		? base
		: join(resolveAppHomeDir(), "host", "standalone");
}

/**
 * Args that add the instructions to a Claude terminal launch, by file so a
 * long text stays out of the command line. Empty for other agents.
 */
export function claudeInstructionArgs(
	db: HostDb,
	launchPresetId: string,
	dir: string = instructionsDir(),
): string[] {
	if (launchPresetId !== "claude") return [];
	const text = getClaudeInstructions(db);
	if (!text) return [];
	mkdirSync(dir, { recursive: true });
	const file = join(dir, FILE_NAME);
	writeFileSync(file, text);
	return ["--append-system-prompt-file", file];
}

/** `session/new` `_meta` that appends the instructions, and any memory, in a Claude chat. */
export function claudeInstructionsMeta(
	db: HostDb,
	memory = "",
): { systemPrompt: { append: string } } | undefined {
	const text = [getClaudeInstructions(db), memory].filter(Boolean).join("\n\n");
	return text ? { systemPrompt: { append: text } } : undefined;
}

function save(db: HostDb, text: string | null) {
	db.insert(hostSettings)
		.values({ id: HOST_SETTINGS_ID, claudeInstructions: text })
		.onConflictDoUpdate({
			target: hostSettings.id,
			set: { claudeInstructions: text },
		})
		.run();
}

/** Settings › General › Instructions for Claude. */
export const claudeInstructionsRouter = router({
	get: protectedProcedure.query(({ ctx }) => {
		const row = ctx.db
			.select({ text: hostSettings.claudeInstructions })
			.from(hostSettings)
			.where(eq(hostSettings.id, HOST_SETTINGS_ID))
			.get();
		return {
			text: getClaudeInstructions(ctx.db),
			isDefault: row?.text === null || row?.text === undefined,
			defaultText: DEFAULT_CLAUDE_INSTRUCTIONS,
		};
	}),
	set: protectedProcedure
		.input(z.object({ text: z.string().max(8_000) }))
		.mutation(({ ctx, input }) => {
			save(ctx.db, input.text.trim());
			return { success: true as const };
		}),
	reset: protectedProcedure.mutation(({ ctx }) => {
		save(ctx.db, null);
		return { success: true as const };
	}),
});
