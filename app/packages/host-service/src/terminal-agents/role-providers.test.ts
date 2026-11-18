import { describe, expect, it } from "bun:test";
import {
	planRoleKeyAdoption,
	roleLaunchArgs,
	slugifyRoleKey,
	supportsRoles,
	uniqueRoleKey,
} from "./role-providers";

const row = (
	over: Partial<Parameters<typeof planRoleKeyAdoption>[0][number]>,
) => ({
	id: "r1",
	parentId: "claude-1",
	roleKey: null,
	label: "Tester",
	argsJson: "[]",
	presetId: "claude",
	...over,
});

describe("role providers", () => {
	it("only Claude runs agents for now", () => {
		expect(supportsRoles("claude")).toBe(true);
		expect(supportsRoles("codex")).toBe(false);
		expect(roleLaunchArgs("codex", "tester", "/c")).toBeNull();
		expect(roleLaunchArgs("claude", "tester", "/c")).toEqual([
			"--agent",
			"tester",
			"--settings",
			"/c/roles/tester.settings.json",
		]);
	});

	it("makes file-safe, unique keys", () => {
		expect(slugifyRoleKey("Business Analyst")).toBe("business-analyst");
		expect(slugifyRoleKey("  ***  ")).toBe("agent");
		expect(uniqueRoleKey("tester", new Set(["tester", "tester-2"]))).toBe(
			"tester-3",
		);
	});
});

describe("planRoleKeyAdoption", () => {
	it("keys a Claude role by its --agent name and others by label", () => {
		expect(
			planRoleKeyAdoption([
				row({
					argsJson: '["--agent","analyst","--settings","/x"]',
					label: "Business Analyst",
				}),
				row({
					id: "r2",
					presetId: "codex",
					label: "Code Reviewer",
					argsJson: '["--profile","review"]',
				}),
			]),
		).toEqual([
			{ id: "r1", key: "analyst", label: "Business Analyst" },
			{ id: "r2", key: "code-reviewer", label: "Code Reviewer" },
		]);
	});

	it("skips providers and rows that already have an agent", () => {
		expect(
			planRoleKeyAdoption([
				row({ parentId: null }),
				row({ id: "r2", roleKey: "tester" }),
			]),
		).toEqual([]);
	});
});
