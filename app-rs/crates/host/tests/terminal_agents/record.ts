// Records host-service's agent-session parsers on scenario.json: the handoff turns of Claude and
// Codex session files, the subagent transcript parsers, the tool input summaries, Claude's
// project folder names and the hook event names. The Rust test in src/terminal_agents/tests.rs
// compares with it (phase 13 step 6-4d-3c).
//
//   cd app/packages/host-service && bun ../../../app-rs/crates/host/tests/terminal_agents/record.ts

import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { claudeProjectDirName } from "../../../../../app/packages/agent-setup/src/claude-project-links";
import { mapEventType } from "../../../../../app/packages/host-service/src/events/map-event-type";
import { claudeSessionFiles } from "../../../../../app/packages/host-service/src/terminal-agents/harness-sessions/claude";
import { codexSessionFiles } from "../../../../../app/packages/host-service/src/terminal-agents/harness-sessions/codex";
import { parseClaudeSubagentTranscript } from "../../../../../app/packages/host-service/src/terminal-agents/subagent-harnesses/claude";
import { parseCodexRolloutTranscript } from "../../../../../app/packages/host-service/src/terminal-agents/subagent-harnesses/codex";
import { genericSubagentHarness } from "../../../../../app/packages/host-service/src/terminal-agents/subagent-harnesses/generic";
import { summarizeToolInput } from "../../../../../app/packages/host-service/src/terminal-agents/subagent-transcript";

const here = import.meta.dir;
const scenario = JSON.parse(readFileSync(join(here, "scenario.json"), "utf8"));
const files = { claude: claudeSessionFiles, codex: codexSessionFiles } as const;
const parsers = {
	claude: (raw: string) => ({ entries: parseClaudeSubagentTranscript(raw) }),
	codex: parseCodexRolloutTranscript,
	generic: (raw: string) => genericSubagentHarness.parseTranscript(raw),
} as const;

const recording = {
	turns: scenario.turns.map((c: { agent: "claude" | "codex"; raw: string }) =>
		files[c.agent].parseTurns?.(c.raw),
	),
	subagents: scenario.subagents.map((c: { parser: keyof typeof parsers; raw: string }) =>
		parsers[c.parser](c.raw),
	),
	summaries: scenario.summaries.map((input: unknown) =>
		summarizeToolInput(input === null ? undefined : input),
	),
	dirNames: scenario.dirNames.map(claudeProjectDirName),
	events: scenario.events.map((e: string) => mapEventType(e)),
};
writeFileSync(join(here, "recording.json"), `${JSON.stringify(recording, null, 1)}\n`);
