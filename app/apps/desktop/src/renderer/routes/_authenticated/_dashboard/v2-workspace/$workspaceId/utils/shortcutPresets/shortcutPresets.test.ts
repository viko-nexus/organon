import { expect, test } from "bun:test";
import { shortcutPresets } from "./shortcutPresets";

test("the shortcut bar keeps scripts but excludes linked provider launchers", () => {
	const provider = { id: "p", agentId: "claude", commands: ["claude"] };
	const script = { id: "s", agentId: undefined, commands: ["bun test"] };
	const cli = { id: "c", agentId: undefined, commands: ["organon"] };
	expect(
		shortcutPresets(
			[provider, script, cli],
			[{ id: "cfg", presetId: "claude", command: "claude", args: [] }],
		),
	).toEqual([script, cli]);
});
