import { describe, expect, test } from "bun:test";
import { shouldCleanCache } from "./storage";

describe("shouldCleanCache", () => {
	test("cleans only when the cache is over the limit, in decimal megabytes", () => {
		expect(shouldCleanCache(500_000_001, 500)).toBe(true);
		expect(shouldCleanCache(500_000_000, 500)).toBe(false);
		expect(shouldCleanCache(9_000_000_000, null)).toBe(false);
	});
});
