import { expect, test } from "bun:test";
import { highestGroupStatus } from "./highestGroupStatus";

test("a group shows the most urgent agent status of its workspaces", () => {
	const entries = new Map([
		["a", { status: "working" as const }],
		["b", { status: "permission" as const }],
		["c", { status: null }],
		["outside", { status: "failed" as const }],
	]);
	expect(highestGroupStatus(entries, ["a", "b", "c"])).toBe("permission");
	expect(highestGroupStatus(entries, ["a", "c"])).toBe("working");
	expect(highestGroupStatus(entries, ["c", "missing"])).toBeNull();
});
