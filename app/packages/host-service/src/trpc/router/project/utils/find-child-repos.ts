import type { Dirent } from "node:fs";
import { readdir, stat } from "node:fs/promises";
import { join } from "node:path";

const SKIPPED_DIRS = new Set(["node_modules"]);

export interface FindChildReposOptions {
	maxDepth?: number;
	limit?: number;
}

async function hasGitEntry(dir: string): Promise<boolean> {
	try {
		await stat(join(dir, ".git"));
		return true;
	} catch {
		return false;
	}
}

async function listSubdirs(dir: string): Promise<string[]> {
	let entries: Dirent[];
	try {
		entries = await readdir(dir, { withFileTypes: true });
	} catch {
		return [];
	}
	return entries
		.filter(
			(entry) =>
				entry.isDirectory() &&
				!entry.name.startsWith(".") &&
				!SKIPPED_DIRS.has(entry.name),
		)
		.map((entry) => join(dir, entry.name))
		.sort();
}

/**
 * Git repositories below `root` that is not a repository itself, so a folder
 * of projects can be imported in one step. Does not descend into a repository.
 */
export async function findChildRepos(
	root: string,
	{ maxDepth = 2, limit = 200 }: FindChildReposOptions = {},
): Promise<string[]> {
	const found: string[] = [];
	let level = [root];
	for (let depth = 1; depth <= maxDepth && level.length > 0; depth++) {
		const next: string[] = [];
		for (const dir of level) {
			for (const child of await listSubdirs(dir)) {
				if (await hasGitEntry(child)) {
					found.push(child);
					if (found.length >= limit) return found.sort();
				} else {
					next.push(child);
				}
			}
		}
		level = next;
	}
	return found.sort();
}
