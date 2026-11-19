/**
 * Gives a worktree the Claude Code context its main checkout has but git does
 * not carry. A worktree holds committed files only, so without this an agent
 * in it misses the project's gitignored `.claude/settings.json` (hooks,
 * permissions), `.claude/settings.local.json` (which `.mcp.json` servers are
 * enabled) and `CLAUDE.local.md`, and the role agents' `memory: local` notes
 * would live and die with the worktree.
 *
 * Auto memory needs nothing here: Claude Code keys it by repository, so
 * worktrees already share the main checkout's.
 */

import { execFile } from "node:child_process";
import {
	appendFile,
	copyFile,
	lstat,
	mkdir,
	readFile,
	symlink,
} from "node:fs/promises";
import { dirname, isAbsolute, join, resolve } from "node:path";
import { promisify } from "node:util";
import { eq } from "drizzle-orm";
import type { HostDb } from "../../../../db";
import { projects, workspaces } from "../../../../db/schema";

const execFileAsync = promisify(execFile);

/** Copied once, when git ignores them in the main checkout. */
export const SHARED_CLAUDE_FILES = [
	".claude/settings.json",
	".claude/settings.local.json",
	"CLAUDE.local.md",
] as const;

/** Linked, so every worktree reads and writes the main checkout's notes. */
export const SHARED_AGENT_MEMORY_DIR = ".claude/agent-memory-local";

export interface ShareClaudeContextResult {
	copied: string[];
	linkedAgentMemory: boolean;
}

async function exists(path: string): Promise<boolean> {
	try {
		await lstat(path);
		return true;
	} catch {
		return false;
	}
}

async function isIgnored(cwd: string, relativePath: string): Promise<boolean> {
	try {
		await execFileAsync("git", [
			"-C",
			cwd,
			"check-ignore",
			"-q",
			"--",
			relativePath,
		]);
		return true;
	} catch {
		return false;
	}
}

async function ignoreInRepo(worktreePath: string, pattern: string) {
	const { stdout } = await execFileAsync("git", [
		"-C",
		worktreePath,
		"rev-parse",
		"--git-path",
		"info/exclude",
	]);
	const relative = stdout.trim();
	const excludeFile = isAbsolute(relative)
		? relative
		: resolve(worktreePath, relative);
	const current = await readFile(excludeFile, "utf8").catch(() => "");
	if (current.split("\n").includes(pattern)) return;
	await mkdir(dirname(excludeFile), { recursive: true });
	const separator = current === "" || current.endsWith("\n") ? "" : "\n";
	await appendFile(excludeFile, `${separator}${pattern}\n`);
}

export async function shareClaudeContext({
	repoPath,
	worktreePath,
}: {
	repoPath: string;
	worktreePath: string;
}): Promise<ShareClaudeContextResult> {
	const result: ShareClaudeContextResult = {
		copied: [],
		linkedAgentMemory: false,
	};
	if (resolve(repoPath) === resolve(worktreePath)) return result;

	for (const file of SHARED_CLAUDE_FILES) {
		const source = join(repoPath, file);
		const target = join(worktreePath, file);
		if (!(await exists(source)) || (await exists(target))) continue;
		if (!(await isIgnored(repoPath, file))) continue;
		await mkdir(dirname(target), { recursive: true });
		await copyFile(source, target);
		result.copied.push(file);
	}

	const memoryLink = join(worktreePath, SHARED_AGENT_MEMORY_DIR);
	if (!(await exists(memoryLink))) {
		const memoryDir = join(repoPath, SHARED_AGENT_MEMORY_DIR);
		await mkdir(memoryDir, { recursive: true });
		await mkdir(dirname(memoryLink), { recursive: true });
		await symlink(memoryDir, memoryLink, "dir");
		// A directory pattern such as `.claude/agent-memory-local/` does not
		// match a symlink, so the link needs a pattern of its own.
		if (!(await isIgnored(worktreePath, SHARED_AGENT_MEMORY_DIR))) {
			await ignoreInRepo(worktreePath, `/${SHARED_AGENT_MEMORY_DIR}`);
		}
		result.linkedAgentMemory = true;
	}

	return result;
}

/**
 * Shares the context into every worktree workspace already on disk, so
 * worktrees made before this existed catch up. Each step skips what is
 * already there, so running it on every start is safe.
 */
export async function shareClaudeContextForWorktrees(
	db: HostDb,
): Promise<number> {
	const rows = db
		.select({
			worktreePath: workspaces.worktreePath,
			repoPath: projects.repoPath,
		})
		.from(workspaces)
		.innerJoin(projects, eq(workspaces.projectId, projects.id))
		.where(eq(workspaces.type, "worktree"))
		.all();
	let shared = 0;
	for (const row of rows) {
		if (!(await exists(row.worktreePath)) || !(await exists(row.repoPath))) {
			continue;
		}
		try {
			const result = await shareClaudeContext(row);
			if (result.copied.length > 0 || result.linkedAgentMemory) shared++;
		} catch (err) {
			console.warn(
				`[share-claude-context] ${row.worktreePath} not shared:`,
				err,
			);
		}
	}
	return shared;
}
