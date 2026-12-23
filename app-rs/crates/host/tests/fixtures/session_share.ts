// Records session-share.ts on scratch trees, for the Rust port's test (6-3c-2b).
// Run from app/packages/host-service (node, whose homedir() follows HOME): node ../../../app-rs/crates/host/tests/fixtures/session_share.ts
import {
	lstatSync,
	mkdirSync,
	mkdtempSync,
	readdirSync,
	readFileSync,
	readlinkSync,
	realpathSync,
	rmSync,
	symlinkSync,
	writeFileSync,
} from "node:fs";
import { homedir, tmpdir } from "node:os";
import { dirname, join } from "node:path";
import {
	shareClaudeSessionState,
	shareCodexSessionState,
} from "../../../../../app/packages/host-service/src/trpc/router/usage/session-share.ts";

type Tree = Record<string, string>;

function snapshot(root: string): Tree {
	const out: Tree = {};
	const walk = (dir: string) => {
		for (const name of readdirSync(dir).sort()) {
			const path = join(dir, name);
			const key = path.slice(root.length + 1);
			const info = lstatSync(path);
			if (info.isSymbolicLink()) {
				out[key] = `link ${readlinkSync(path).replaceAll(root, "$ROOT")}`;
			} else if (info.isDirectory()) {
				out[key] = "dir";
				walk(path);
			} else {
				const mode = (info.mode & 0o777).toString(8);
				out[key] = `file ${mode} ${readFileSync(path, "utf8")}`;
			}
		}
	};
	walk(root);
	return out;
}

/** Builds a tree from `entries`: `dir`, `file <text>`, `link <target>`, in key order. */
function build(root: string, entries: Tree): void {
	for (const [key, value] of Object.entries(entries)) {
		const path = join(root, key);
		mkdirSync(dirname(path), { recursive: true });
		if (value === "dir") mkdirSync(path, { recursive: true });
		else if (value.startsWith("file "))
			writeFileSync(path, value.slice(5), { mode: 0o644 });
		else symlinkSync(value.slice(5).replaceAll("$ROOT", root), path);
	}
}

interface Case {
	name: string;
	agent: "claude" | "codex";
	profile: string;
	main: string;
	setup: Tree;
}

const fresh = { "home/.claude-work": "dir" };
const cases: Case[] = [
	{
		name: "a fresh profile links every entry",
		agent: "claude",
		profile: "home/.claude-work",
		main: "home/.claude",
		setup: fresh,
	},
	{
		name: "existing trees merge into main",
		agent: "claude",
		profile: "home/.claude-work",
		main: "home/.claude",
		setup: {
			"home/.claude-work/projects/a/x.jsonl": "file p",
			"home/.claude-work/projects/a/deep/y.jsonl": "file y",
			"home/.claude-work/todos/t.json": "file t",
			"home/.claude-work/todos/link": "link $ROOT/elsewhere",
			"home/.claude/projects/b/z.jsonl": "file m",
			"home/.claude/projects/a/w.jsonl": "file w",
		},
	},
	{
		name: "conflicts stay in the pending folder",
		agent: "claude",
		profile: "home/.claude-work",
		main: "home/.claude",
		setup: {
			"home/.claude-work/projects/a/x.jsonl": "file p",
			"home/.claude-work/projects/f/inner": "file dir-vs-file",
			"home/.claude-work/projects/g": "file file-vs-dir",
			"home/.claude/projects/a/x.jsonl": "file m",
			"home/.claude/projects/f": "file a file",
			"home/.claude/projects/g/h": "file in a dir",
		},
	},
	{
		name: "an interrupted merge is finished",
		agent: "claude",
		profile: "home/.claude-work",
		main: "home/.claude",
		setup: {
			"home/.claude/projects/old.jsonl": "file old",
			"home/.claude-work/projects": "link $ROOT/home/.claude/projects",
			"home/.claude-work/projects.organon-merge/a/z.jsonl": "file z",
			"home/.claude-work/todos.organon-merge/t": "file t",
		},
	},
	{
		name: "history records are separated and appended",
		agent: "claude",
		profile: "home/.claude-work",
		main: "home/.claude",
		setup: {
			"home/.claude/history.jsonl": "file a",
			"home/.claude-work/history.jsonl": "file b\nc\n",
		},
	},
	{
		name: "a profile that is an alias of main is refused",
		agent: "claude",
		profile: "home/.claude-alias",
		main: "home/.claude",
		setup: {
			"home/.claude/projects/a": "file a",
			"home/.claude-alias": "link $ROOT/home/.claude",
		},
	},
	{
		name: "the default homes are refused",
		agent: "claude",
		profile: "home/.config/claude",
		main: "home/.claude",
		setup: { "home/.config/claude/projects/a": "file a" },
	},
	{
		name: "the home itself is refused",
		agent: "codex",
		profile: "home",
		main: "home/.codex",
		setup: { "home/sessions/a": "file a" },
	},
	{
		name: "config, identity and links stay as they are",
		agent: "claude",
		profile: "home/.claude-work",
		main: "home/.claude",
		setup: {
			"home/.claude-work/settings.json": "file {}",
			"home/.claude-work/.claude.json": "file {}",
			"home/.claude-work/skills/s/SKILL.md": "file s",
			"home/.claude-work/projects": "link $ROOT/nowhere",
			"home/.claude-work/sessions": "file not a folder",
			"home/.claude-work/history.jsonl": "dir",
			"home/.claude/todos": "file main has a file",
			"home/.claude-work/todos/t": "file t",
		},
	},
	{
		name: "a Codex home pools its rollouts",
		agent: "codex",
		profile: "home/.codex-work",
		main: "home/.codex",
		setup: {
			"home/.codex-work/sessions/2026/01/01/r.jsonl": "file r",
			"home/.codex-work/auth.json": 'file {"account":"work"}',
			"home/.codex/sessions/2026/01/02/q.jsonl": "file q",
			"home/.codex/auth.json": 'file {"account":"personal"}',
			"home/.codex/history.jsonl": "file m\n",
		},
	},
	{
		name: "numbered history captures drain in order, from their offsets",
		agent: "codex",
		profile: "home/.codex-work",
		main: "home/.codex",
		setup: {
			"home/.codex-work/history.jsonl.organon-merge": "file 0\n",
			"home/.codex-work/history.jsonl.organon-merge-10": "file 10\n",
			"home/.codex-work/history.jsonl.organon-merge-2": "file skip2\n",
			"home/.codex-work/history.jsonl.organon-merge-2.offset": "file  +6 ",
			"home/.codex-work/history.jsonl.organon-merge-01": "file 01\n",
			"home/.codex-work/history.jsonl.organon-merge-1": "file 1\n",
			"home/.codex-work/history.jsonl.organon-merge-3": "file 3\n",
			"home/.codex-work/history.jsonl.organon-merge-3.offset": "file -1",
			"home/.codex-work/history.jsonl.organon-merge-4": "file 4\n",
			"home/.codex-work/history.jsonl.organon-merge-4.offset": "file 999",
			"home/.codex-work/history.jsonl.organon-merge-5": "file 5\n",
			"home/.codex-work/history.jsonl.organon-merge-5.offset": "file x1",
			"home/.codex-work/history.jsonl.organon-merge-1a": "file ignored\n",
			"home/.codex-work/history.jsonl.organon-merge-6/x": "file a folder",
			"home/.codex-work/history.jsonl": "file live\n",
			"home/.codex-work/history.jsonl.organon-merge-7": "file 7\n",
		},
	},
	{
		name: "a replaced history file is linked again",
		agent: "codex",
		profile: "home/.codex-work",
		main: "home/.codex-main",
		setup: {
			"home/.codex-main/history.jsonl": "file a\n",
			"home/.codex-work/history.jsonl": "file forked\n",
			"home/.codex-work/history.jsonl.organon-merge": "file old\n",
			"home/.codex-work/history.jsonl.organon-merge.offset": "file 4\n",
		},
	},
];

const vectors = [];
for (const c of cases) {
	const root = realpathSync(mkdtempSync(join(tmpdir(), "session-share-")));
	try {
		build(root, c.setup);
		process.env.HOME = join(root, "home");
		if (homedir() !== process.env.HOME) throw new Error("homedir() ignores HOME");
		const before = snapshot(root);
		const share =
			c.agent === "claude" ? shareClaudeSessionState : shareCodexSessionState;
		share(join(root, c.profile), join(root, c.main));
		vectors.push({ ...c, setup: undefined, before, after: snapshot(root) });
	} finally {
		rmSync(root, { recursive: true, force: true });
	}
}
writeFileSync(
	join(import.meta.dirname, "session_share.json"),
	`${JSON.stringify(vectors, null, "\t")}\n`,
);
