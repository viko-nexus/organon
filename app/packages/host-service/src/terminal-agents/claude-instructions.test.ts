import { Database } from "bun:sqlite";
import { afterEach, describe, expect, it } from "bun:test";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { drizzle } from "drizzle-orm/bun-sqlite";
import { migrate } from "drizzle-orm/bun-sqlite/migrator";
import type { HostDb } from "../db";
import * as schema from "../db/schema";
import type { HostServiceContext } from "../types";
import {
	claudeInstructionArgs,
	claudeInstructionsMeta,
	claudeInstructionsRouter,
	DEFAULT_CLAUDE_INSTRUCTIONS,
	getClaudeInstructions,
} from "./claude-instructions";

const MIGRATIONS_FOLDER = resolve(import.meta.dir, "../../drizzle");
let dir = "";
afterEach(() => {
	if (dir) rmSync(dir, { recursive: true, force: true });
});

function setup() {
	const db = drizzle(new Database(":memory:"), { schema });
	migrate(db, { migrationsFolder: MIGRATIONS_FOLDER });
	const ctx = { db, isAuthenticated: true } as unknown as HostServiceContext;
	return {
		db: db as unknown as HostDb,
		caller: claudeInstructionsRouter.createCaller(ctx),
	};
}

describe("Claude instructions", () => {
	it("starts with the owner's rules: short, overview and advice, facts, no over-promising", async () => {
		const { db, caller } = setup();
		expect(DEFAULT_CLAUDE_INSTRUCTIONS).toContain("short sentences");
		expect(DEFAULT_CLAUDE_INSTRUCTIONS).toContain("overview");
		expect(DEFAULT_CLAUDE_INSTRUCTIONS).toContain("recommendation");
		expect(DEFAULT_CLAUDE_INSTRUCTIONS).toContain("fact");
		expect(DEFAULT_CLAUDE_INSTRUCTIONS).toContain("over-promise");
		expect(getClaudeInstructions(db)).toBe(DEFAULT_CLAUDE_INSTRUCTIONS);
		expect(await caller.get()).toEqual({
			text: DEFAULT_CLAUDE_INSTRUCTIONS,
			isDefault: true,
			defaultText: DEFAULT_CLAUDE_INSTRUCTIONS,
		});
	});

	it("saves the owner's own text, none, or the default again", async () => {
		const { db, caller } = setup();
		await caller.set({ text: "Be brief." });
		expect(getClaudeInstructions(db)).toBe("Be brief.");
		await caller.set({ text: "" });
		expect(getClaudeInstructions(db)).toBe("");
		await caller.reset();
		expect((await caller.get()).isDefault).toBe(true);
	});

	it("gives a Claude terminal launch a file with the text, and no other agent", () => {
		const { db } = setup();
		dir = mkdtempSync(join(tmpdir(), "claude-instructions-"));
		const args = claudeInstructionArgs(db, "claude", dir);
		expect(args[0]).toBe("--append-system-prompt-file");
		expect(readFileSync(args[1] ?? "", "utf8")).toBe(
			DEFAULT_CLAUDE_INSTRUCTIONS,
		);
		expect(claudeInstructionArgs(db, "codex", dir)).toEqual([]);
	});

	it("adds nothing when the owner cleared the text", async () => {
		const { db, caller } = setup();
		dir = mkdtempSync(join(tmpdir(), "claude-instructions-"));
		await caller.set({ text: "  " });
		expect(claudeInstructionArgs(db, "claude", dir)).toEqual([]);
		expect(claudeInstructionsMeta(db)).toBeUndefined();
	});

	it("appends the text to a Claude chat's system prompt", () => {
		const { db } = setup();
		expect(claudeInstructionsMeta(db)).toEqual({
			systemPrompt: { append: DEFAULT_CLAUDE_INSTRUCTIONS },
		});
	});

	it("adds the memory after the instructions, and alone when the instructions are cleared", async () => {
		const { db, caller } = setup();
		expect(claudeInstructionsMeta(db, "MEMORY")).toEqual({
			systemPrompt: { append: `${DEFAULT_CLAUDE_INSTRUCTIONS}\n\nMEMORY` },
		});
		await caller.set({ text: "" });
		expect(claudeInstructionsMeta(db, "MEMORY")).toEqual({
			systemPrompt: { append: "MEMORY" },
		});
	});
});
