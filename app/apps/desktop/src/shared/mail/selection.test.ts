import { describe, expect, test } from "bun:test";
import {
	clickSelection,
	groupByMailbox,
	mailKey,
	parseMailKey,
	sortMailSummaries,
} from "./selection";

const keys = ["a|INBOX|5", "a|INBOX|4", "b|INBOX|9", "a|INBOX|3"];
const [, k4, k9, k3] = keys as [string, string, string, string];

describe("mail keys", () => {
	test("round-trip, folders with a bar included", () => {
		const key = mailKey({ accountId: "a", folder: "Work|2026", uid: 7 });
		expect(parseMailKey(key)).toEqual({
			accountId: "a",
			folder: "Work|2026",
			uid: 7,
		});
	});
});

describe("clickSelection", () => {
	test("toggle adds and removes one email and moves the anchor", () => {
		let state = clickSelection(
			{ selected: new Set(), anchor: null },
			keys,
			k4,
			"toggle",
		);
		expect([...state.selected]).toEqual(["a|INBOX|4"]);
		state = clickSelection(state, keys, k4, "toggle");
		expect(state.selected.size).toBe(0);
		expect(state.anchor).toBe("a|INBOX|4");
	});

	test("range selects from the anchor to the clicked email, either way", () => {
		const start = clickSelection(
			{ selected: new Set(), anchor: null },
			keys,
			k3,
			"toggle",
		);
		const range = clickSelection(start, keys, k4, "range");
		expect([...range.selected].sort()).toEqual(
			["a|INBOX|3", "a|INBOX|4", "b|INBOX|9"].sort(),
		);
	});

	test("range without an anchor selects just the clicked email", () => {
		const state = clickSelection(
			{ selected: new Set(), anchor: null },
			keys,
			k9,
			"range",
		);
		expect([...state.selected]).toEqual(["b|INBOX|9"]);
	});
});

describe("groupByMailbox", () => {
	test("groups the selection per account and folder for one command each", () => {
		expect(groupByMailbox(keys)).toEqual([
			{ accountId: "a", folder: "INBOX", uids: [5, 4, 3] },
			{ accountId: "b", folder: "INBOX", uids: [9] },
		]);
	});
});

describe("sortMailSummaries", () => {
	const list = [
		{
			uid: 1,
			date: "2026-11-20T00:00:00Z",
			seen: true,
			from: { name: "Zed", address: "z@x" },
		},
		{
			uid: 2,
			date: "2026-11-21T00:00:00Z",
			seen: false,
			from: { name: "", address: "ana@x" },
		},
		{
			uid: 3,
			date: "2026-11-19T00:00:00Z",
			seen: false,
			from: { name: "Budi", address: "b@x" },
		},
	];
	test("orders by date, sender or unread first", () => {
		expect(sortMailSummaries(list, "newest").map((m) => m.uid)).toEqual([
			2, 1, 3,
		]);
		expect(sortMailSummaries(list, "oldest").map((m) => m.uid)).toEqual([
			3, 1, 2,
		]);
		expect(sortMailSummaries(list, "sender").map((m) => m.uid)).toEqual([
			2, 3, 1,
		]);
		expect(sortMailSummaries(list, "unread").map((m) => m.uid)).toEqual([
			2, 3, 1,
		]);
	});
});
