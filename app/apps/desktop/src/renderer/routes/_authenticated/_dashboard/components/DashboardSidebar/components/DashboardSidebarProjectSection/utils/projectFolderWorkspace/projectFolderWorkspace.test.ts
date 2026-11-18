import { describe, expect, it } from "bun:test";
import { pickProjectFolderWorkspace } from "./projectFolderWorkspace";

const ws = (
	id: string,
	over: Partial<Parameters<typeof pickProjectFolderWorkspace>[0][number]> = {},
) => ({
	id,
	projectId: "p1",
	hostId: "h1",
	type: "local" as const,
	createdAt: new Date("2026-11-19T00:00:00Z"),
	...over,
});

describe("pickProjectFolderWorkspace", () => {
	it("picks the oldest local workspace of the project on that host", () => {
		const picked = pickProjectFolderWorkspace(
			[
				ws("newer", { createdAt: new Date("2026-11-19T05:00:00Z") }),
				ws("worktree", { type: "worktree", createdAt: new Date(0) }),
				ws("older", { createdAt: "2026-11-18T05:00:00Z" }),
				ws("other-project", { projectId: "p2", createdAt: new Date(0) }),
				ws("other-host", { hostId: "h2", createdAt: new Date(0) }),
			],
			"p1",
			"h1",
		);
		expect(picked?.id).toBe("older");
	});

	it("is null when the project has no local workspace there", () => {
		expect(
			pickProjectFolderWorkspace(
				[ws("w", { type: "worktree" }), ws("s", { type: "session" })],
				"p1",
				"h1",
			),
		).toBeNull();
	});
});
