import { expect, test } from "bun:test";
import { acpStartModes } from "@organon/chat/core";
import { KNOWN_MODES } from "./modeCopy";

// The New Workspace screen labels a start mode from acpStartModes, the chat from the
// agent's own mode name; only house copy keeps both the same.
test("every start mode a chat can open in has house copy", () => {
	for (const preset of ["claude", "codex", "agy"]) {
		const start = acpStartModes(preset);
		expect(KNOWN_MODES[start?.defaultModeId ?? ""]).toBeDefined();
	}
	expect(KNOWN_MODES["accept-edits"]).toBe(KNOWN_MODES.acceptEdits);
});
