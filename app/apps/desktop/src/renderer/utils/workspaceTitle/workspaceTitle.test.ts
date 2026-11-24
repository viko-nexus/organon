import { describe, expect, it } from "bun:test";
import { workspaceTitle } from "./workspaceTitle";

describe("workspaceTitle", () => {
	it("names a project's main folder after its project", () => {
		expect(
			workspaceTitle({
				type: "local",
				name: "local",
				projectName: "siprodev-app",
			}),
		).toBe("siprodev-app");
	});

	it("keeps a name the owner gave the main folder", () => {
		expect(
			workspaceTitle({
				type: "local",
				name: "Development",
				projectName: "perizinan-bandung",
			}),
		).toBe("Development");
	});

	it("keeps the names of worktrees and sessions", () => {
		expect(
			workspaceTitle({ type: "worktree", name: "local", projectName: "infra" }),
		).toBe("local");
		expect(
			workspaceTitle({
				type: "session",
				name: "General Chat",
				projectName: null,
			}),
		).toBe("General Chat");
	});

	it("falls back to the name when the project is unknown", () => {
		expect(
			workspaceTitle({ type: "local", name: "local", projectName: null }),
		).toBe("local");
	});
});
