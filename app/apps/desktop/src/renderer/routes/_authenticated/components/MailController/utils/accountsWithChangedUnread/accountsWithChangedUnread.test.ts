import { describe, expect, test } from "bun:test";
import { accountsWithChangedUnread } from "./accountsWithChangedUnread";

describe("accountsWithChangedUnread", () => {
	test("lists the accounts whose unread count moved", () => {
		expect(
			accountsWithChangedUnread(
				{ work: 2, home: 0, yahoo: 0 },
				{ work: 2, home: 1, yahoo: 2 },
			).sort(),
		).toEqual(["home", "yahoo"]);
	});

	test("counts an account that appears or goes away as changed", () => {
		expect(accountsWithChangedUnread({ old: 3 }, { fresh: 1 }).sort()).toEqual([
			"fresh",
			"old",
		]);
		expect(accountsWithChangedUnread(undefined, { work: 0, home: 4 })).toEqual([
			"home",
		]);
	});

	test("is empty when nothing moved", () => {
		expect(accountsWithChangedUnread({ work: 2 }, { work: 2 })).toEqual([]);
	});
});
