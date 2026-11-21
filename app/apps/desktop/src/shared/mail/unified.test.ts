import { describe, expect, test } from "bun:test";
import { mergeInboxes } from "./unified";

describe("mergeInboxes", () => {
	test("merges accounts newest first and keeps the limit", () => {
		const a = [
			{ accountId: "a", uid: 1, date: "2026-11-21T10:00:00Z" },
			{ accountId: "a", uid: 2, date: "2026-11-19T10:00:00Z" },
		];
		const b = [{ accountId: "b", uid: 7, date: "2026-11-20T10:00:00Z" }];
		expect(
			mergeInboxes([a, b], 2).map((m) => `${m.accountId}${m.uid}`),
		).toEqual(["a1", "b7"]);
	});
});
