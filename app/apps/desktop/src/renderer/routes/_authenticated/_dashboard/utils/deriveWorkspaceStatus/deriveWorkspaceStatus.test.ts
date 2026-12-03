import { describe, expect, test } from "bun:test";
import { deriveWorkspaceStatus } from "./deriveWorkspaceStatus";

describe("deriveWorkspaceStatus", () => {
	test("a working terminal shows a status but is not unread", () => {
		expect(
			deriveWorkspaceStatus({
				terminalStatuses: ["working", "idle"],
				hasManualUnread: false,
			}),
		).toEqual({ status: "working", isUnread: false });
	});

	test("a manual unread mark reads as review", () => {
		expect(
			deriveWorkspaceStatus({
				terminalStatuses: [],
				hasManualUnread: true,
			}),
		).toEqual({ status: "review", isUnread: true });
	});
});
