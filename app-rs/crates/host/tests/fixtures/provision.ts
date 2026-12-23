// Records agent-setup's profile provisioning on scratch trees, for the Rust port's test
// (6-3c-2c). Run from app/packages/agent-setup: bun ../../../app-rs/crates/host/tests/fixtures/provision.ts
// The home goes in as `homeDir` and HOME (bun's os.homedir() keeps its first answer).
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
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import {
	provisionClaudeProfile,
	provisionCodexProfile,
} from "../../../../../app/packages/agent-setup/src/provider-profiles";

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
				out[key] = `file ${mode} ${readFileSync(path, "utf8").replaceAll(root, "$ROOT")}`;
			}
		}
	};
	walk(root);
	return out;
}

function build(root: string, entries: Tree): void {
	for (const [key, value] of Object.entries(entries)) {
		const path = join(root, key);
		mkdirSync(dirname(path), { recursive: true });
		if (value === "dir") mkdirSync(path, { recursive: true });
		else if (value.startsWith("file "))
			writeFileSync(path, value.slice(5).replaceAll("$ROOT", root), {
				mode: 0o644,
			});
		else symlinkSync(value.slice(5).replaceAll("$ROOT", root), path);
	}
}

interface Case {
	name: string;
	agent: "claude" | "codex";
	profile: string;
	runs?: number;
	setup: Tree;
}

const settings = JSON.stringify({
	"10": "ten",
	"2": "two",
	model: "opus",
	hooks: { Stop: [] },
	apiKeyHelper: "/bin/key",
	env: { A: "1", ANTHROPIC_API_KEY: "secret", "3": "x" },
	permissions: { allow: ["Bash(ls)"], deny: [] },
	numbers: [1e21, 0.1, -0, 1.5, 100, 1e-7, 123456789012345680000],
	text: "ü \u0001 \u2028 \"q\" \\",
	empty: {},
});
const claudeDefault: Tree = {
	"home/.claude/skills/s/SKILL.md": "file s",
	"home/.claude/plugins/p.json": "file {}",
	"home/.claude/agents": "dir",
	"home/.claude/CLAUDE.md": "file # Mine\n",
	"home/.claude/settings.json": `file ${settings}`,
	"home/.claude.json": `file ${JSON.stringify({
		oauthAccount: { emailAddress: "me@example.com" },
		mcpServers: { a: { command: "x" } },
		theme: "dark",
		projects: {},
	})}`,
};
const staleHooks = JSON.stringify({
	hooks: {
		Stop: [
			{
				hooks: [
					{ type: "command", command: "/Users/x/.organon/hooks/notify.sh" },
					{ type: "command", command: "echo mine" },
				],
			},
			null,
			"junk",
		],
		Custom: [
			{ hooks: [{ type: "command", command: "/Users/x/.organon-dev/hooks/notify.sh" }] },
		],
		Mine: [{ matcher: "x", hooks: [{ type: "command", command: "echo keep" }] }],
		Odd: { not: "an array" },
		PreToolUse: [
			{
				matcher: "Artifact",
				hooks: [{ type: "command", command: "$ORGANON_HOME_DIR/hooks/artifact-guard.sh" }],
			},
		],
		SessionStart: [{ hooks: [{ type: "command", command: null }, "plain"] }],
	},
	model: "user's own",
});
const cases: Case[] = [
	{
		name: "a fresh Claude profile, then again",
		agent: "claude",
		profile: "home/.claude-work",
		runs: 2,
		setup: {
			...claudeDefault,
			"home/.claude-work/.claude.json": `file ${JSON.stringify({ oauthAccount: { emailAddress: "work@example.com" } })}`,
		},
	},
	{
		name: "a Claude profile the user changed",
		agent: "claude",
		profile: "home/.claude-work",
		setup: {
			...claudeDefault,
			"home/.claude-work/CLAUDE.md": "file # Edited\n",
			"home/.claude-work/plugins": "dir",
			"home/.claude-work/agents": "link $ROOT/elsewhere-real",
			"elsewhere-real": "dir",
			"home/.claude-work/commands": "link $ROOT/gone",
			"home/.claude-work/output-styles": "file mine",
			"home/.claude-work/settings.json": `file ${JSON.stringify({ model: "sonnet", text: "kept", hooks: JSON.parse(staleHooks).hooks })}`,
			"home/.claude-work/.organon-profile.json": `file ${JSON.stringify({
				version: 1,
				sharedFrom: "/old",
				files: { "CLAUDE.md": "nope", other: 3 },
				keys: { "settings.json": { model: '"opus"', permissions: '"old"' }, x: 1 },
			})}`,
		},
	},
	{
		name: "a Claude profile with no login yet",
		agent: "claude",
		profile: "home/.claude-new",
		setup: claudeDefault,
	},
	{
		name: "a Claude default with nothing to share",
		agent: "claude",
		profile: "home/.claude-work",
		setup: { "home/.claude-work/.claude.json": "file {}" },
	},
	{
		name: "the default Claude home is never provisioned",
		agent: "claude",
		profile: "home/.claude",
		setup: claudeDefault,
	},
	{
		name: "a Codex home, then again",
		agent: "codex",
		profile: "home/.codex-work",
		runs: 2,
		setup: {
			"home/.codex/prompts/p.md": "file p",
			"home/.codex/config.toml": 'file model = "o3"\n',
			"home/.codex/AGENTS.md": "file agents\n",
			"home/.codex-work/hooks.json": `file ${staleHooks}`,
			"home/.codex-work/AGENTS.md": "file their own\n",
		},
	},
	{
		name: "a Codex home with hooks that are not an object",
		agent: "codex",
		profile: "home/.codex-work",
		setup: {
			"home/.codex-work/hooks.json": 'file {"hooks": [1], "x": 1}',
		},
	},
];

const vectors = [];
for (const c of cases) {
	const root = realpathSync(mkdtempSync(join(tmpdir(), "provision-")));
	try {
		build(root, c.setup);
		const homeDir = join(root, "home");
		process.env.HOME = homeDir;
		process.env.ORGANON_HOME_DIR = join(homeDir, ".organon");
		delete process.env.CODEX_HOME;
		const before = snapshot(root);
		for (let run = 0; run < (c.runs ?? 1); run++) {
			if (c.agent === "claude")
				await provisionClaudeProfile(join(root, c.profile), { homeDir });
			else await provisionCodexProfile(join(root, c.profile), { homeDir });
		}
		vectors.push({ ...c, setup: undefined, before, after: snapshot(root) });
	} finally {
		rmSync(root, { recursive: true, force: true });
	}
}
writeFileSync(
	join(import.meta.dir, "provision.json"),
	`${JSON.stringify(vectors, null, "\t")}\n`,
);
