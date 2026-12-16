import { expect, test } from "bun:test";
import { isRolePreset, shortcutPresets } from "./shortcutPresets";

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

test("a shortcut of a phase 4 role, whose row is gone, is not run as saved", () => {
	const agents = [
		{ id: "cfg", presetId: "claude", command: "claude", args: [] },
	];
	const role = { agentId: "gone", commands: ["claude --agent deployer"] };
	expect(isRolePreset(role, agents)).toBe(true);
	expect(isRolePreset({ ...role, agentId: "cfg" }, agents)).toBe(false);
	expect(isRolePreset({ ...role, agentId: undefined }, agents)).toBe(false);
	expect(isRolePreset({ ...role, commands: ["claude"] }, agents)).toBe(false);
});
