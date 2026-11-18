import { describe, expect, it } from "bun:test";
import { claudeRoleAgentName, skillRows } from "./claude-role";

describe("claudeRoleAgentName", () => {
	it("reads --agent from a Claude role's own args", () => {
		expect(
			claudeRoleAgentName({
				presetId: "claude",
				roleArgs: ["--agent", "tester", "--settings", "/x.json"],
			}),
		).toBe("tester");
		expect(
			claudeRoleAgentName({
				presetId: "claude",
				roleArgs: ["--agent=deployer"],
			}),
		).toBe("deployer");
	});

	it("is null for other providers, a missing name or an unsafe one", () => {
		expect(
			claudeRoleAgentName({ presetId: "codex", roleArgs: ["--agent", "x"] }),
		).toBeNull();
		expect(
			claudeRoleAgentName({ presetId: "claude", roleArgs: ["--agent"] }),
		).toBeNull();
		expect(
			claudeRoleAgentName({
				presetId: "claude",
				roleArgs: ["--agent", "../x"],
			}),
		).toBeNull();
		expect(
			claudeRoleAgentName({
				presetId: "claude",
				roleArgs: ["--model", "opus"],
			}),
		).toBeNull();
	});
});

describe("skillRows", () => {
	const installed = [
		{ name: "dataviz" },
		{ name: "superpowers:brainstorming" },
	];

	it("lists selected skills first, including ones not installed", () => {
		expect(skillRows(installed, ["security-review", "dataviz"], "")).toEqual([
			{ name: "security-review", checked: true },
			{ name: "dataviz", checked: true },
			{ name: "superpowers:brainstorming", checked: false },
		]);
	});

	it("filters by name, ignoring case", () => {
		expect(skillRows(installed, [], "BRAIN")).toEqual([
			{ name: "superpowers:brainstorming", checked: false },
		]);
	});
});
