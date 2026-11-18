import { afterEach, beforeEach, describe, expect, test } from "bun:test";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { findChildRepos } from "./find-child-repos";

let root: string;

function makeRepo(...parts: string[]): string {
	const dir = join(root, ...parts);
	mkdirSync(join(dir, ".git"), { recursive: true });
	return dir;
}

beforeEach(() => {
	root = mkdtempSync(join(tmpdir(), "find-child-repos-"));
});

afterEach(() => {
	rmSync(root, { recursive: true, force: true });
});

describe("findChildRepos", () => {
	test("finds repositories one and two levels down, sorted", async () => {
		const b = makeRepo("b-repo");
		const a = makeRepo("a-repo");
		const nested = makeRepo("group", "nested-repo");
		mkdirSync(join(root, "plain-folder"));

		expect(await findChildRepos(root)).toEqual([a, b, nested]);
	});

	test("does not descend into a repository or past maxDepth", async () => {
		const outer = makeRepo("outer");
		makeRepo("outer", "inner");
		makeRepo("one", "two", "three");

		expect(await findChildRepos(root)).toEqual([outer]);
		expect(await findChildRepos(root, { maxDepth: 3 })).toEqual([
			join(root, "one", "two", "three"),
			outer,
		]);
	});

	test("skips hidden folders and node_modules, and accepts a .git file", async () => {
		makeRepo(".hidden-repo");
		makeRepo("node_modules", "some-package");
		const linked = join(root, "linked-worktree");
		mkdirSync(linked);
		writeFileSync(join(linked, ".git"), "gitdir: /elsewhere\n");

		expect(await findChildRepos(root)).toEqual([linked]);
	});

	test("stops at the limit", async () => {
		makeRepo("a");
		makeRepo("b");
		makeRepo("c");

		expect(await findChildRepos(root, { limit: 2 })).toHaveLength(2);
	});

	test("returns nothing for a missing folder", async () => {
		expect(await findChildRepos(join(root, "missing"))).toEqual([]);
	});
});
