import type { HostDb } from "../db";
import { projectIdForScope } from "./runner";
import { createMemoryStore } from "./store";

/** The memory block for a chat in this workspace; "" when there is none or it cannot be read. */
export function memoryPromptFor(db: HostDb, scopeId: string): string {
	try {
		return createMemoryStore().promptBlock(projectIdForScope(db, scopeId));
	} catch (error) {
		console.warn("[memory] could not read memory for a new chat", error);
		return "";
	}
}

/** Antigravity reads `_meta.antigravity.systemPrompt.append` on `session/new`. */
export function agyMemoryMeta(memory: string) {
	return memory
		? { antigravity: { systemPrompt: { append: memory } } }
		: undefined;
}

/** codex-acp sends `CODEX_CONFIG` to `thread/start`; Codex adds `developer_instructions` to the prompt. */
export function codexMemoryEnv(memory: string): Record<string, string> {
	return memory
		? { CODEX_CONFIG: JSON.stringify({ developer_instructions: memory }) }
		: {};
}
