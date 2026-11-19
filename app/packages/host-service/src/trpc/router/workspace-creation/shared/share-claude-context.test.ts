import { Database } from "bun:sqlite";
import { afterEach, beforeEach, describe, expect, it } from "bun:test";
import {
	existsSync,
	lstatSync,
	mkdirSync,
	mkdtempSync,
	readFileSync,
	readlinkSync,
	realpathSync,
	rmSync,
	writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { drizzle } from "drizzle-orm/bun-sqlite";
import { migrate } from "drizzle-orm/bun-sqlite/migrator";
import { simpleGit } from "simple-git";
import type { HostDb } from "../../../../db";
import * as schema from "../../../../db/schema";
import {
	shareClaudeContext,
	shareClaudeContextForWorktrees,
} from "./share-claude-context";

let root: string;
let repo: string;
let worktree: string;

beforeEach(async () => {
	root = realpathSync(mkdtempSync(join(tmpdir(), "share-claude-context-")));
	repo = join(root, "repo");
	worktree = join(root, "worktree");
	mkdirSync(join(repo, ".claude"), { recursive: true });
	const git = simpleGit(repo);
	await git.init();
	await git.addConfig("user.email", "test@example.com");
	await git.addConfig("user.name", "Test");
	await git.addConfig("core.excludesFile", join(root, "no-global-ignore"));
	writeFileSync(
		join(repo, ".gitignore"),
		".claude/settings.json\n.claude/settings.local.json\nCLAUDE.local.md\n",
	);
	writeFileSync(join(repo, "CLAUDE.md"), "# Project rules\n");
	await git.add([".gitignore", "CLAUDE.md"]);
	await git.commit("init");
	await git.raw(["worktree", "add", worktree, "-b", "work"]);
});

afterEach(() => {
	rmSync(root, { recursive: true, force: true });
});

describe("shareClaudeContext", () => {
	it("copies the ignored Claude settings and local instructions into the worktree", async () => {
		writeFileSync(join(repo, ".claude/settings.json"), '{"hooks":{}}');
		writeFileSync(
			join(repo, ".claude/settings.local.json"),
			'{"enabledMcpjsonServers":["chronicle"]}',
		);
		writeFileSync(join(repo, "CLAUDE.local.md"), "Personal notes\n");

		const result = await shareClaudeContext({
			repoPath: repo,
			worktreePath: worktree,
		});

		expect(result.copied.sort()).toEqual([
			".claude/settings.json",
			".claude/settings.local.json",
			"CLAUDE.local.md",
		]);
		expect(
			readFileSync(join(worktree, ".claude/settings.local.json"), "utf8"),
		).toBe('{"enabledMcpjsonServers":["chronicle"]}');
		expect(await simpleGit(worktree).raw(["status", "--porcelain"])).toBe("");
	});

	it("leaves a file the worktree already has, and skips one git does not ignore", async () => {
		mkdirSync(join(worktree, ".claude"), { recursive: true });
		writeFileSync(join(repo, ".claude/settings.json"), "main");
		writeFileSync(join(worktree, ".claude/settings.json"), "worktree");
		rmSync(join(repo, ".gitignore"));
		writeFileSync(join(repo, ".gitignore"), ".claude/settings.json\n");
		writeFileSync(join(repo, "CLAUDE.local.md"), "not ignored here");

		const result = await shareClaudeContext({
			repoPath: repo,
			worktreePath: worktree,
		});

		expect(result.copied).toEqual([]);
		expect(readFileSync(join(worktree, ".claude/settings.json"), "utf8")).toBe(
			"worktree",
		);
		expect(existsSync(join(worktree, "CLAUDE.local.md"))).toBe(false);
	});

	it("links the role agents' local memory to the main checkout, ignored by git", async () => {
		const result = await shareClaudeContext({
			repoPath: repo,
			worktreePath: worktree,
		});

		const link = join(worktree, ".claude/agent-memory-local");
		expect(result.linkedAgentMemory).toBe(true);
		expect(lstatSync(link).isSymbolicLink()).toBe(true);
		expect(readlinkSync(link)).toBe(join(repo, ".claude/agent-memory-local"));
		writeFileSync(join(link, "note.md"), "shared");
		expect(
			readFileSync(join(repo, ".claude/agent-memory-local/note.md"), "utf8"),
		).toBe("shared");
		expect(await simpleGit(worktree).raw(["status", "--porcelain"])).toBe("");
		expect(await simpleGit(repo).raw(["status", "--porcelain"])).toBe("");
	});

	it("keeps a memory folder the worktree already has", async () => {
		mkdirSync(join(worktree, ".claude/agent-memory-local"), {
			recursive: true,
		});

		const result = await shareClaudeContext({
			repoPath: repo,
			worktreePath: worktree,
		});

		expect(result.linkedAgentMemory).toBe(false);
		expect(
			lstatSync(join(worktree, ".claude/agent-memory-local")).isDirectory(),
		).toBe(true);
	});

	it("does nothing for the main checkout itself", async () => {
		writeFileSync(join(repo, ".claude/settings.json"), "main");

		const result = await shareClaudeContext({
			repoPath: repo,
			worktreePath: repo,
		});

		expect(result).toEqual({ copied: [], linkedAgentMemory: false });
		expect(existsSync(join(repo, ".claude/agent-memory-local"))).toBe(false);
	});
});

describe("shareClaudeContextForWorktrees", () => {
	it("catches up worktree workspaces on disk and skips local ones and missing folders", async () => {
		writeFileSync(join(repo, ".claude/settings.local.json"), "{}");
		const sqlite = drizzle(new Database(":memory:"), { schema });
		const db = sqlite as unknown as HostDb;
		migrate(sqlite, {
			migrationsFolder: join(import.meta.dir, "../../../../../drizzle"),
		});
		db.insert(schema.projects)
			.values({
				id: "p1",
				repoPath: repo,
			} as typeof schema.projects.$inferInsert)
			.run();
		for (const [id, type, path] of [
			["w1", "worktree", worktree],
			["w2", "local", repo],
			["w3", "worktree", join(root, "gone")],
		] as const) {
			db.insert(schema.workspaces)
				.values({
					id,
					projectId: "p1",
					type,
					worktreePath: path,
					branch: id,
				} as typeof schema.workspaces.$inferInsert)
				.run();
		}

		expect(await shareClaudeContextForWorktrees(db)).toBe(1);
		expect(existsSync(join(worktree, ".claude/settings.local.json"))).toBe(
			true,
		);
		expect(existsSync(join(root, "gone"))).toBe(false);
		expect(await shareClaudeContextForWorktrees(db)).toBe(0);
	});
});
