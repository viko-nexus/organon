import { expect, test } from "bun:test";
import { firstBadRule, ruleLines } from "./ruleLines";

test("one rule per line, without blank lines", () => {
	expect(ruleLines("Bash(gh pr merge *)\n\n  WebFetch \n")).toEqual([
		"Bash(gh pr merge *)",
		"WebFetch",
	]);
	expect(ruleLines(" \n")).toEqual([]);
});

test("a command written without its tool is not a rule", () => {
	expect(
		firstBadRule([
			"Bash(ssh *)",
			"Edit(./**)",
			"mcp__github__*",
			"gh pr merge *",
		]),
	).toBe("gh pr merge *");
	expect(firstBadRule(["Bash(ssh *"])).toBe("Bash(ssh *");
	expect(firstBadRule(["bash(ssh *)"])).toBe("bash(ssh *)");
	expect(firstBadRule(["Bash(ssh *)", "WebFetch"])).toBeNull();
});
