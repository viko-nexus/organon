import { boolean, defineConfig, string } from "@organon/cli-framework";
import { linguiMacroPlugin } from "@organon/i18n/bun-plugin";
import { CANONICAL_URLS } from "@organon/shared/constants";
import pkg from "./package.json" with { type: "json" };

const VERSION = pkg.version;

export default defineConfig({
	name: "organon",
	version: VERSION,
	commandsDir: "./src/commands",
	outfile: "./dist/organon",
	plugins: [linguiMacroPlugin],
	define: {
		"process.env.ORGANON_VERSION": JSON.stringify(VERSION),
		"process.env.ORGANON_CLI_CHANNEL": JSON.stringify(
			process.env.ORGANON_CLI_CHANNEL ?? "standalone",
		),
		"process.env.NEXT_PUBLIC_ROOT_DOMAIN": JSON.stringify(
			process.env.NEXT_PUBLIC_ROOT_DOMAIN || "organon.localhost",
		),
	},
	globals: {
		json: boolean().desc("Output as JSON (auto-on under CI/agent envs)"),
		quiet: boolean().desc("Output IDs only"),
		apiKey: string()
			.env("ORGANON_API_KEY")
			.desc("Use a Organon API key (sk_live_…) instead of OAuth login"),
	},
	audiences: () =>
		process.env.ORGANON_CLI_AUDIENCE === "internal" ||
		process.env.ORGANON_SANDBOX_WORKSPACE_ID
			? ["internal", "public"]
			: ["public"],
	sandbox: () => Boolean(process.env.ORGANON_SANDBOX_WORKSPACE_ID),
	help: {
		tagline: "Command your fleet of coding agents from any shell.",
		docsUrl: `${CANONICAL_URLS.DOCS}/cli/getting-started`,
		tip: "`organon` is an alias for `organon`. Agents in Organon terminals already have both on PATH — tell them to use it.",
		sections: [
			{
				title: "Workspaces & agents",
				commands: [
					"workspaces",
					"worktrees",
					"environments",
					"sessions",
					"agents",
					"terminals",
					"panes",
					"ports",
					"snapshot",
					"scripts",
				],
			},
			{ title: "Tasks & automations", commands: ["tasks", "automations"] },
			{ title: "Pages", commands: ["pages"] },
			{
				title: "Plugins",
				commands: ["plugins", "mcp", "skills"],
			},
			{
				title: "Hosts & projects",
				commands: ["hosts", "projects", "start", "status", "stop"],
			},
			{
				title: "Account & app",
				commands: [
					"auth",
					"connections",
					"integrations",
					"organization",
					"settings",
					"update",
					"feedback",
				],
			},
			{
				title: "Shell & tooling",
				commands: ["completion", "schema", "config"],
			},
		],
		examples: [
			{
				cmd: 'organon ws create --local --project <id> --name fix-tests --branch fix-tests --agent claude --prompt "fix the flaky tests"',
				desc: "Spin up an isolated workspace and put an agent to work",
			},
			{
				cmd: "organon terminals read --local --workspace <id> --terminal <id>",
				desc: "Peek at what an agent is doing right now",
			},
			{
				cmd: 'organon automations create --name nightly-audit --local --project <id> --rrule "FREQ=DAILY" --prompt "audit deps"',
				desc: "Schedule a recurring agent run",
			},
		],
	},
});
