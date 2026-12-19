// The agent launch catalog and test vectors for app-rs/crates/host/src/terminal_agents/launch.rs,
// written by the TypeScript original: the model, effort and mode catalogs
// (app/packages/shared/src/agent-models.ts), and what the launch builders and validators
// (agent-prompt-launch.ts, host-service trpc/router/agents/agents.ts) return for a set of inputs.
// Run from the repository root:
//
//   bun run app-rs/scripts/agent-launch.ts          # write both files
//   bun run app-rs/scripts/agent-launch.ts --check  # fail when either file is stale
//
// CI runs --check, so a catalog change that skips this fails before Rust launches a stale list.

import { readFileSync, writeFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import {
	AGENT_EFFORT_SUPPORT,
	AGENT_MODE_SUPPORT,
	AGENT_MODEL_SUPPORT,
	buildAgentEffortArgs,
	buildAgentModeArgs,
	buildAgentModelArgs,
	buildAgentModelEnv,
	getAgentEfforts,
	isCuratedAgentModel,
	resolveAgentLaunchPresetId,
} from "../../app/packages/shared/src/agent-models";
import {
	agentCommandText,
	buildArgvCommand,
	envOverlayPrefix,
	hasShellSyntax,
	quoteShellToken,
} from "../../app/packages/shared/src/agent-prompt-launch";
import {
	buildAgentCommandString,
	validateAgentEffortSelection,
	validateAgentForkSelection,
	validateAgentModelSelection,
	validateAgentModeSelection,
	validateAgentResumeSelection,
} from "../../app/packages/host-service/src/trpc/router/agents/agents";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");
const dir = path.join(root, "app-rs/crates/host/src/terminal_agents");
const catalogPath = path.join(dir, "agent_launch_catalog.json");
const vectorsPath = path.join(dir, "agent_launch_vectors.json");

function refusal(run: () => void): string | null {
	try {
		run();
		return null;
	} catch (error) {
		return error instanceof Error ? error.message : String(error);
	}
}

function outcome<T>(run: () => T): { ok: T } | { error: string } {
	try {
		return { ok: run() };
	} catch (error) {
		return { error: error instanceof Error ? error.message : String(error) };
	}
}

const catalog = {
	models: AGENT_MODEL_SUPPORT,
	efforts: AGENT_EFFORT_SUPPORT,
	modes: AGENT_MODE_SUPPORT,
};

const presets = [
	...new Set([
		...AGENT_MODEL_SUPPORT.map((entry) => entry.presetId),
		...AGENT_EFFORT_SUPPORT.map((entry) => entry.presetId),
		...AGENT_MODE_SUPPORT.map((entry) => entry.presetId),
		"unknown",
	]),
];

const selections = presets.flatMap((presetId) => {
	const models = AGENT_MODEL_SUPPORT.find((e) => e.presetId === presetId)?.models ?? [];
	const effortSupport = AGENT_EFFORT_SUPPORT.find((e) => e.presetId === presetId);
	const variant = Object.values(effortSupport?.modelVariants ?? {})
		.flatMap((ladder) => Object.values(ladder))
		.find((id) => !models.some((model) => model.id === id));
	const ladderModel = Object.keys(effortSupport?.modelVariants ?? {})[0];
	const modelCases = [
		...new Set([
			undefined,
			"bogus",
			models[0]?.id,
			models[1]?.id,
			models.at(-1)?.id,
			ladderModel,
			variant,
		]),
	].filter((model, index) => index === 0 || model !== undefined);
	const effortCases = [
		undefined,
		"bogus",
		...new Set(effortSupport?.efforts.map((effort) => effort.id) ?? []),
	];
	return modelCases.flatMap((model) =>
		effortCases.map((effort) => ({
			presetId,
			model: model ?? null,
			effort: effort ?? null,
			curated: model ? isCuratedAgentModel(presetId, model) : null,
			efforts: getAgentEfforts(presetId, model).map((option) => option.id),
			modelArgs: buildAgentModelArgs(presetId, model, effort),
			effortArgs: buildAgentEffortArgs(presetId, effort, model),
			modelEnv: Object.entries(buildAgentModelEnv(presetId, model)),
			modelRefusal: refusal(() =>
				validateAgentModelSelection(presetId, "Label", model),
			),
			effortRefusal: refusal(() =>
				validateAgentEffortSelection(presetId, "Label", effort, model),
			),
		})),
	);
});

const modes = presets.flatMap((presetId) => {
	const ids = AGENT_MODE_SUPPORT.find((e) => e.presetId === presetId)?.modes ?? [];
	return [undefined, "bogus", ...ids.map((mode) => mode.id)].map((mode) => ({
		presetId,
		mode: mode ?? null,
		args: buildAgentModeArgs(presetId, mode),
		refusal: refusal(() => validateAgentModeSelection(presetId, "Label", mode)),
	}));
});

const shellCommands = [
	"claude",
	"/usr/local/bin/claude --flag",
	"claude | tee log",
	"a && b",
	"a; b",
	"a > out",
	"cat < in",
	"(sub)",
	"echo *",
	"echo a?b",
	"echo \\*",
	"echo '*'",
	'echo "*"',
	"echo # note",
	"echo a#b",
	"echo '#'",
	"echo $#",
	"echo $HOME",
	"echo ${HOME}",
	'echo "${HOME}"',
	"echo ${}",
	"echo ${unclosed",
	'echo "${a b}"',
	"echo ${a b}",
	"echo $'a*b'",
	"echo $'unclosed",
	"echo 'unclosed",
	'echo "unclosed',
	"echo \\$x",
	"echo $$",
	"echo $?",
	"echo $*",
	"FOO=1 claude",
	"echo a\\ b",
	'echo "a\\"b*"',
	"echo `date`",
	"echo ~",
	"npx -y @scope/agent@latest",
	"",
	"   ",
	"echo é*",
	"echo\u00a0a*",
	"echo $'a\\'b' *",
	"x # y ${}",
	"${} # y",
];

const tokens = [
	"",
	"plain",
	"a b",
	"it's",
	"~/bin",
	"%job",
	"=x",
	"a=b",
	"--flag=v",
	"$HOME",
	"é",
	"-",
	"@scope/pkg",
];

const config = {
	id: "cfg",
	presetId: "claude",
	label: "Claude",
	command: "claude",
	args: ["--verbose"],
	promptTransport: "argv" as const,
	promptArgs: [] as string[],
	resumeArgs: ["--resume"],
	forkArgs: ["--resume", "{sessionId}", "--fork-session"],
	env: {},
};

const commandCases: Array<{
	config: typeof config;
	prompt: string;
	modelArgs: string[];
	resumeSessionId?: string;
	forkSessionId?: string;
}> = [
	{ config, prompt: "", modelArgs: [] },
	{ config, prompt: "fix the bug", modelArgs: ["--model", "opus"] },
	{ config, prompt: "-starts with dash", modelArgs: [] },
	{ config: { ...config, promptArgs: ["-p"] }, prompt: "-dash", modelArgs: [] },
	{ config, prompt: "", modelArgs: [], resumeSessionId: "abc-123" },
	{ config, prompt: "go on", modelArgs: [], resumeSessionId: "it's \u001b[0m" },
	{ config, prompt: "", modelArgs: [], forkSessionId: "abc" },
	{
		config: { ...config, forkArgs: ["--session-id={sessionId}"] },
		prompt: "",
		modelArgs: [],
		forkSessionId: "s1",
	},
	{ config: { ...config, forkArgs: ["fork"] }, prompt: "", modelArgs: [], forkSessionId: "s2" },
	{
		config: { ...config, promptTransport: "stdin" as never, promptArgs: ["exec", "-"] },
		prompt: "line one\r\nline\ttwo\u001b[31m red",
		modelArgs: ["-c", "model_reasoning_effort=high"],
	},
	{
		config: { ...config, promptTransport: "stdin" as never },
		prompt: "contains ORGANON_PROMPT_00000000000000000000000000000001 already",
		modelArgs: [],
	},
	{
		config: { ...config, command: "FOO=1 claude | tee log", args: [] },
		prompt: "it's here",
		modelArgs: [],
	},
	{
		config: { ...config, command: "/Applications/My Agent/agent", args: [] },
		prompt: "",
		modelArgs: [],
	},
	{ config: { ...config, command: "", args: [] }, prompt: "", modelArgs: [] },
	{ config, prompt: "\u001b[0m", modelArgs: [] },
	...["x$$y", "a$&b", "p$`q", "z$'w", "$1"].map((forkSessionId) => ({
		config: { ...config, forkArgs: ["--fork", "--session-id={sessionId}{sessionId}"] },
		prompt: "",
		modelArgs: [],
		forkSessionId,
	})),
	{ config, prompt: "", modelArgs: [], resumeSessionId: "" },
];

const RANDOM_ID = "00000000-0000-0000-0000-000000000001";

const vectors = {
	selections,
	modes,
	launchPresets: [
		["pi", "omp"],
		["pi", "/opt/bin/OMP.exe --x"],
		["pi", "  omp"],
		["pi", "C:\\tools\\omp.exe"],
		["pi", "pi"],
		["claude", ""],
	].map(([presetId, command]) => ({
		presetId,
		command,
		launch: resolveAgentLaunchPresetId(presetId as string, command as string),
	})),
	shellSyntax: shellCommands.map((command) => ({
		command,
		...outcome(() => hasShellSyntax(command)),
	})),
	tokens: tokens.map((value) => ({
		value,
		token: quoteShellToken(value),
		arg: buildArgvCommand([value]),
	})),
	commandText: [
		["claude", []],
		["claude | tee", []],
		["claude | tee", ["--x"]],
		["my agent", ["a b"]],
	].map(([command, args]) => ({
		command,
		args,
		text: agentCommandText(command as string, args as string[]),
	})),
	envOverlay: [
		[],
		[
			["A", "1"],
			["B", "it's"],
		],
	].map((entries) => ({
		entries,
		prefix: envOverlayPrefix(Object.fromEntries(entries)),
	})),
	commands: commandCases.map((c) => ({
		...c,
		randomId: RANDOM_ID,
		...outcome(() =>
			buildAgentCommandString(c.config, c.prompt, c.modelArgs, {
				resumeSessionId: c.resumeSessionId,
				forkSessionId: c.forkSessionId,
				randomId: RANDOM_ID,
			}),
		),
	})),
	resumeRefusals: [
		[[], "abc"],
		[["--resume"], "abc"],
		[["--resume"], "\u001b[0m"],
		[["--resume"], "  "],
	].map(([resumeArgs, id]) => ({
		resumeArgs,
		id,
		refusal: refusal(() =>
			validateAgentResumeSelection(
				{ label: "Label", resumeArgs: resumeArgs as string[] },
				id as string,
			),
		),
	})),
	forkRefusals: [
		[[], "abc"],
		[["fork"], "abc"],
		[["fork"], "\t"],
	].map(([forkArgs, id]) => ({
		forkArgs,
		id,
		refusal: refusal(() =>
			validateAgentForkSelection(
				{ label: "Label", forkArgs: forkArgs as string[] },
				id as string,
			),
		),
	})),
};

const files: Array<[string, string]> = [
	[catalogPath, `${JSON.stringify(catalog, null, "\t")}\n`],
	[vectorsPath, `${JSON.stringify(vectors)}\n`],
];

if (process.argv.includes("--check")) {
	const stale = files.filter(([file, text]) => {
		try {
			return readFileSync(file, "utf8") !== text;
		} catch {
			return true;
		}
	});
	if (stale.length > 0) {
		console.error(
			`Stale: ${stale.map(([file]) => path.relative(root, file)).join(", ")}. Run bun run app-rs/scripts/agent-launch.ts`,
		);
		process.exit(1);
	}
	console.log("agent launch catalog and vectors are current");
} else {
	for (const [file, text] of files) writeFileSync(file, text);
	console.log(
		`${presets.length} presets, ${selections.length} selections, ${vectors.commands.length} commands, to ${path.relative(root, dir)}`,
	);
}
