import type { GoldenCase } from "./harness";
import { WORKSPACE_ID } from "./host";

const PROJECT_ID = "00000000-0000-4000-8000-000000000003";
const WS = ["--workspace", WORKSPACE_ID];

/** Read commands: each runs twice, as `<name>.json` with --json and `<name>.txt` as a person sees it. */
const READS: Record<string, string[]> = {
	"auth.whoami": ["auth", "whoami"],
	"organization.list": ["organization", "list"],
	"organization.members.list": ["organization", "members", "list"],
	"hosts.list": ["hosts", "list"],
	status: ["status"],
	"projects.list": ["projects", "list", "--local"],
	"workspaces.list": ["workspaces", "list", "--local"],
	"workspaces.list.default-host": ["workspaces", "list"],
	"workspaces.get": ["workspaces", "get", WORKSPACE_ID, "--local"],
	"worktrees.list": ["worktrees", "list", "--local", "--project", PROJECT_ID],
	"terminals.list": ["terminals", "list", "--local", ...WS],
	"terminals.read": [
		"terminals",
		"read",
		"--local",
		...WS,
		"--terminal",
		"term-1",
	],
	"agents.list": ["agents", "list", "--local"],
	"sessions.list": ["sessions", "list", "--local", ...WS],
	"panes.list": ["panes", "list", ...WS],
	"browser.list": ["browser", "list", ...WS],
	snapshot: ["snapshot"],
	"automations.list": ["automations", "list"],
	"skills.list": ["skills", "list"],
	"skills.library.list": ["skills", "library", "list"],
	"settings.list": ["settings", "list"],
	"config.check": ["config", "check"],
};

/** Output that is text either way, and errors. */
const OTHERS: GoldenCase[] = [
	{ file: "version.txt", argv: ["--version"] },
	{ file: "completion.zsh.txt", argv: ["completion", "zsh"] },
	{ file: "completion.bash.txt", argv: ["completion", "bash"] },
	{ file: "error.invalid-shell.txt", argv: ["completion", "fish"] },
	{ file: "error.unknown-command.txt", argv: ["nope"] },
	{ file: "error.unknown-option.txt", argv: ["workspaces", "list", "--nope"] },
	{
		file: "error.missing-option.txt",
		argv: ["terminals", "list", "--local"],
	},
	{
		file: "error.missing-option.json",
		argv: ["terminals", "list", "--local", "--json"],
	},
];

// The table cuts the temp path before it can be normalised.
const JSON_ONLY = new Set(["skills.list"]);

export const COMMAND_CASES: GoldenCase[] = [
	...Object.entries(READS).flatMap(([name, argv]) => [
		{ file: `commands/${name}.json`, argv: [...argv, "--json"] },
		...(JSON_ONLY.has(name) ? [] : [{ file: `commands/${name}.txt`, argv }]),
	]),
	...OTHERS.map((item) => ({ ...item, file: `commands/${item.file}` })),
];
