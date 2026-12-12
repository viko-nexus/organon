import { describe, expect, test } from "bun:test";
import { providerRows } from "./providerRows";

describe("providerRows", () => {
	test("signed-in providers are Connected, the rest Other", () => {
		const { connected, other } = providerRows([
			{ agent: "codex" },
			{ agent: "codex" },
			{ agent: "claude" },
		]);
		expect(connected.map((row) => [row.id, row.accounts])).toEqual([
			["claude", 1],
			["codex", 2],
		]);
		expect(other.map((row) => row.id)).toEqual(["grok", "agy", "opencode"]);
	});

	test("the search filters both sections by name", () => {
		const { connected, other } = providerRows([{ agent: "claude" }], "anti");
		expect(connected).toEqual([]);
		expect(other.map((row) => row.id)).toEqual(["agy"]);
	});
});
