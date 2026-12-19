// Records what host-service does with scenario.json when it launches a terminal's shell: the
// stripped environment, the launch arguments, the ready-marker check, the bootstrap env, the
// full PTY environment, the fish rewrite of heredoc prompt launches and the OSC 133;A scanner.
// The Rust test in src/terminal/launch.rs must match recording.json (phase 13 step 6-4d-2b).
//
//   cd app/packages/host-service && bun ../../../app-rs/crates/host/tests/terminal/record.ts

import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import {
	buildFishPromptCommandString,
	buildPromptCommandString,
	parsePromptHeredocCommand,
} from "../../../../../app/packages/shared/src/agent-prompt-launch";
import { createScanState, scanForShellReady } from "../../../../../app/packages/shared/src/shell-ready-scanner";
import {
	buildV2TerminalEnv,
	getShellBootstrapEnv,
	getShellLaunchArgs,
	shellLaunchExpectsReadyMarker,
	stripTerminalRuntimeEnv,
} from "../../../../../app/packages/host-service/src/terminal/env";

const here = import.meta.dir;
const scenario = JSON.parse(readFileSync(join(here, "scenario.json"), "utf8"));
const root = mkdtempSync(join(tmpdir(), "organon-launch-record-"));
const homes: Record<string, string> = {};
for (const [name, files] of Object.entries(scenario.homes as Record<string, Record<string, string>>)) {
	const home = join(root, name);
	mkdirSync(home, { recursive: true });
	for (const [path, text] of Object.entries(files)) {
		mkdirSync(dirname(join(home, path)), { recursive: true });
		writeFileSync(join(home, path), text);
	}
	homes[name] = home;
}
// Paths differ between this run and the test's: each home is written as <home:name>.
const anonymize = (value: unknown): unknown =>
	JSON.parse(
		Object.entries(homes).reduce(
			(text, [name, home]) => text.replaceAll(home, `<home:${name}>`),
			JSON.stringify(value),
		),
	);

const launches = [];
for (const home of Object.keys(homes)) {
	for (const shell of scenario.shells) {
		const organonHomeDir = homes[home];
		launches.push({
			home,
			shell,
			args: getShellLaunchArgs({ shell, organonHomeDir }),
			marker: shellLaunchExpectsReadyMarker({ shell, organonHomeDir }),
			bootstrap: getShellBootstrapEnv({
				shell,
				organonHomeDir,
				baseEnv: { HOME: "/Users/u", ZDOTDIR: "" },
			}),
		});
	}
}
const envs = scenario.envs.map((e: Record<string, unknown>) =>
	buildV2TerminalEnv({ ...(e as never), organonHomeDir: homes[e.home as string] }),
);
const prompts = scenario.prompts.map((p: never) => {
	const text = buildPromptCommandString(p);
	const parsed = parsePromptHeredocCommand(text);
	return {
		text,
		parsed,
		fish: parsed
			? buildFishPromptCommandString({ ...parsed, promptFilePath: "/tmp/organon-launch-prompt-t.txt" })
			: null,
	};
});
const notPrompts = scenario.notPrompts.map((t: string) => parsePromptHeredocCommand(t));
const scans = scenario.scans.map((chunks: string[]) => {
	const state = createScanState();
	return chunks.map((chunk) => {
		const result = scanForShellReady(state, new TextEncoder().encode(chunk));
		return { output: new TextDecoder().decode(result.output), matched: result.matched };
	});
});

const recording = anonymize({
	strip: stripTerminalRuntimeEnv(scenario.strip),
	launches,
	envs,
	prompts,
	notPrompts,
	scans,
});
rmSync(root, { recursive: true, force: true });
writeFileSync(join(here, "recording.json"), `${JSON.stringify(recording, null, "\t")}\n`);
console.log("recorded", join(here, "recording.json"));
