import { describe, expect, test } from "bun:test";
import {
	effectiveAgentRow,
	planLegacyRoleAdoption,
	type RoleRowLike,
	roleOwnArgs,
} from "./agent-roles";

const row = (overrides: Partial<RoleRowLike>): RoleRowLike => ({
	id: "id",
	presetId: "custom",
	iconId: null,
	label: "Label",
	command: "claude",
	argsJson: "[]",
	promptTransport: "argv",
	promptArgsJson: "[]",
	resumeArgsJson: "[]",
	forkArgsJson: "[]",
	envJson: "{}",
	displayOrder: 0,
	parentId: null,
	...overrides,
});

const claude = row({
	id: "claude-row",
	presetId: "claude",
	label: "Claude",
	argsJson: JSON.stringify(["--dangerously-skip-permissions"]),
	resumeArgsJson: JSON.stringify(["--resume"]),
	forkArgsJson: JSON.stringify(["--resume", "{sessionId}", "--fork-session"]),
	envJson: JSON.stringify({ A: "1" }),
});

describe("effectiveAgentRow", () => {
	test("a role launches with its provider's command, then its own args", () => {
		const tester = row({
			id: "tester",
			label: "Tester",
			command: "ignored",
			parentId: "claude-row",
			argsJson: JSON.stringify(["--agent", "tester"]),
			resumeArgsJson: JSON.stringify(["--ignored"]),
			envJson: JSON.stringify({ B: "2" }),
		});
		const effective = effectiveAgentRow(tester, claude);
		expect(effective.id).toBe("tester");
		expect(effective.label).toBe("Tester");
		expect(effective.presetId).toBe("claude");
		expect(effective.command).toBe("claude");
		expect(JSON.parse(effective.argsJson)).toEqual([
			"--dangerously-skip-permissions",
			"--agent",
			"tester",
		]);
		expect(JSON.parse(effective.resumeArgsJson)).toEqual(["--resume"]);
		expect(JSON.parse(effective.envJson)).toEqual({ A: "1", B: "2" });
	});

	test("rows without a parent, or with a missing one, are unchanged", () => {
		expect(effectiveAgentRow(claude, undefined)).toBe(claude);
		const orphan = row({ parentId: "gone" });
		expect(effectiveAgentRow(orphan, undefined)).toBe(orphan);
	});
});

describe("roleOwnArgs", () => {
	test("drops the provider's args from the front only", () => {
		expect(
			roleOwnArgs(
				["--dangerously-skip-permissions", "--agent", "tester"],
				["--dangerously-skip-permissions"],
			),
		).toEqual(["--agent", "tester"]);
		expect(roleOwnArgs(["--agent", "tester"], ["--x"])).toEqual([
			"--agent",
			"tester",
		]);
	});
});

describe("planLegacyRoleAdoption", () => {
	test("moves --agent custom rows under the provider with the same command", () => {
		const legacy = row({
			id: "dev",
			argsJson: JSON.stringify([
				"--dangerously-skip-permissions",
				"--agent",
				"developer",
				"--settings",
				"/x/developer.settings.json",
			]),
			displayOrder: 22,
		});
		const plain = row({ id: "mine", argsJson: JSON.stringify(["--foo"]) });
		expect(planLegacyRoleAdoption([claude, legacy, plain])).toEqual([
			{
				id: "dev",
				parentId: "claude-row",
				presetId: "claude",
				args: [
					"--agent",
					"developer",
					"--settings",
					"/x/developer.settings.json",
				],
			},
		]);
	});

	test("leaves rows alone when no provider shares the command", () => {
		const legacy = row({
			id: "dev",
			command: "other",
			argsJson: JSON.stringify(["--agent", "developer"]),
		});
		expect(planLegacyRoleAdoption([claude, legacy])).toEqual([]);
	});
});
