// Records host-service's screen mirror on mirror_scenario.json: the mode tracker
// (@xterm/headless plus the pty daemon's TerminalModes) after each step, the transcript rebuilt
// from a stream, and the transcript bounds. The Rust test in src/terminal/mirror.rs compares
// vt100 with it (phase 13 step 6-4d-2b-2).
//
//   cd app/packages/host-service && bun ../../../app-rs/crates/host/tests/terminal/record_mirror.ts

import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { TerminalModes } from "../../../../../app/packages/pty-daemon/src/TerminalModes/TerminalModes";
import {
	boundTranscriptText,
	buildBoundedTerminalSessionTranscript,
} from "../../../../../app/packages/shared/src/session-handoff";
import { createModeTracker } from "../../../../../app/packages/host-service/src/terminal/terminal-mode-tracker";
import { reconstructTerminalTranscript } from "../../../../../app/packages/host-service/src/terminal/terminal-transcript";

const here = import.meta.dir;
const scenario = JSON.parse(readFileSync(join(here, "mirror_scenario.json"), "utf8"));
const encode = (text: string) => new TextEncoder().encode(text);
const decode = (bytes: Uint8Array | null) => (bytes ? new TextDecoder().decode(bytes) : null);

const trackers = scenario.trackers.map(
	(c: { cols: number; rows: number; restoreFrom?: string; steps: Record<string, unknown>[] }) => {
		const tracker = createModeTracker(c.cols, c.rows);
		let restored = null;
		if (c.restoreFrom !== undefined) {
			const modes = new TerminalModes();
			modes.feed(encode(c.restoreFrom));
			restored = modes.snapshot();
			tracker.restoreModes(restored);
		}
		const steps = c.steps.map((step) => {
			if (typeof step.feed === "string") tracker.feed(encode(step.feed));
			if (Array.isArray(step.resize)) tracker.resize(step.resize[0], step.resize[1]);
			const cursor = tracker.cursorPosition();
			return {
				preamble: decode(tracker.buildPreamble()),
				bracketed: tracker.isBracketedPasteActive(),
				focus: tracker.isFocusReportingActive(),
				cursor: [cursor.x, cursor.y],
				snapshot: tracker.snapshot(),
				last5: tracker.snapshot(5).text,
			};
		});
		tracker.dispose();
		return { restored, steps };
	},
);
const transcripts = scenario.transcripts.map((t: { stream: string; cols: number; rows: number }) =>
	reconstructTerminalTranscript(t.stream, { cols: t.cols, rows: t.rows }),
);
const bounds = scenario.bounds.map((b: { text: string; max: number }) => boundTranscriptText(b.text, b.max));
const sessionTranscripts = scenario.sessionTranscripts.map((s: { raw: string; max: number }) =>
	buildBoundedTerminalSessionTranscript(s.raw, s.max),
);
writeFileSync(
	join(here, "mirror_recording.json"),
	`${JSON.stringify({ trackers, transcripts, bounds, sessionTranscripts }, null, "\t")}\n`,
);
console.log("recorded", join(here, "mirror_recording.json"));
