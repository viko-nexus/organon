// The shipped Claude role defaults and test vectors for
// app-rs/crates/host/src/procedures/claude_roles.rs, written by the TypeScript original
// (app/packages/host-service/src/terminal-agents/claude-roles/). Run from the repository root:
//
//   bun run app-rs/scripts/claude-roles-vectors.ts [out.json]
//
// The default output is app-rs/crates/host/src/procedures/claude_roles.json. Run it again
// whenever role-defaults.ts, role-file.ts or claude-roles.ts changes.

import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import {
	defaultRoleFileText,
	defaultRoleSettingsText,
	ensureClaudeRoleFiles,
} from "../../app/packages/host-service/src/terminal-agents/claude-roles/claude-roles";
import {
	CLAUDE_ROLE_DEFAULTS,
	CLAUDE_ROLE_NAMES,
} from "../../app/packages/host-service/src/terminal-agents/claude-roles/role-defaults";
import {
	baseEntries,
	parseRoleFile,
	renderRoleFile,
} from "../../app/packages/host-service/src/terminal-agents/claude-roles/role-file";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");
const out =
	process.argv[2] ??
	path.join(root, "app-rs/crates/host/src/procedures/claude_roles.json");

const texts = [
	"Just a body\n",
	"---\r\nname: crlf\r\nskills: [a, \"b\", 'c']\r\n---\r\n\r\nBody\r\n",
	"---\nname: open\nno end\n",
	"---\n---\n",
	"---\n---\nbody right away",
	"---\nlead line\nname: x\n  more\nskills: a, b ,, c\nmemory: 'project'\n---\nP",
	"---\nskills:\n  - one\n  -two\n  - 'three'\n  -\n- four\nmemory: nope\n---\n\nPersona\n\n<!-- organon:skills -->\n## Skills\nold\n<!-- /organon:skills -->\n\n\nTail\n",
	"---\nname: x y\nmy key: z\ncolor: red \nskills: []\nmemory:\n---\n   body　\n",
	"---\nskills: \"\"\nmemory: \"user\"\n---\n<!-- organon:skills -->a<!-- /organon:skills --><!-- organon:skills -->b<!-- /organon:skills -->",
	"no frontmatter\n---\nname: x\n---\n",
	"---\nname: dup\nskills:\n  - a\nmemory: local\nskills: [b]\nmemory: user\nextra: 1\n---\nBody",
];

const fieldSets = [
	{ persona: "  Persona text  \n", skills: ["s1", "plugin:s2"], memory: "local" },
	{ persona: "", skills: [], memory: null },
	{ persona: "Only memory", skills: [], memory: "project" },
	{ persona: "Only skills", skills: ["x"], memory: null },
] as const;

const labels = [
	"Ops Lead",
	"Ünïcödé — Agent: #1 \"quoted\" 'x'",
	"  tabs\tand\nnewlines  ",
	"emoji 😀 and ١٢٣ digits",
	"___...---",
];

const scratch = mkdtempSync(path.join(tmpdir(), "claude-roles-vectors-"));
const newRoleFiles = labels.map((label, i) => ({ name: `new-role-${i}`, label }));
for (const { name, label } of newRoleFiles) {
	await ensureClaudeRoleFiles(scratch, name, label);
}
const newRoles = newRoleFiles.map(({ name, label }) => ({
	name,
	label,
	agentText: readFileSync(path.join(scratch, "agents", `${name}.md`), "utf8"),
	settingsText: readFileSync(
		path.join(scratch, "roles", `${name}.settings.json`),
		"utf8",
	),
}));
rmSync(scratch, { recursive: true, force: true });

const data = {
	names: [...CLAUDE_ROLE_NAMES],
	defaults: Object.fromEntries(
		CLAUDE_ROLE_NAMES.map((name) => [
			name,
			{
				...CLAUDE_ROLE_DEFAULTS[name],
				fileText: defaultRoleFileText(name),
				settingsText: defaultRoleSettingsText(name),
			},
		]),
	),
	parse: texts.map((text) => ({ text, parsed: parseRoleFile(text) })),
	render: texts.flatMap((text) =>
		fieldSets.map((fields) => ({
			entries: parseRoleFile(text).entries,
			fields,
			text: renderRoleFile(parseRoleFile(text).entries, {
				...fields,
				skills: [...fields.skills],
			}),
		})),
	),
	baseEntries: [
		baseEntries({ name: "a", description: "d" }),
		baseEntries({ name: "b", description: "d: x", color: "red" }),
	],
	newRoles,
};
writeFileSync(out, `${JSON.stringify(data, null, "\t")}\n`);
console.log(
	`${data.names.length} defaults, ${data.parse.length} parse, ${data.render.length} render, ${newRoles.length} new roles, to ${out}`,
);
