import { describe, expect, test } from "bun:test";
import {
	advancedOpensByDefault,
	hasCustomAdvancedSettings,
} from "./advancedSettings";

const defaults = {
	branchPrefixMode: null,
	branchPrefixCustom: null,
	namingInstructions: null,
	worktreeBaseDir: null,
	sparseCheckoutPaths: [],
};

describe("hasCustomAdvancedSettings", () => {
	test("is false while every field keeps its default", () => {
		expect(hasCustomAdvancedSettings(defaults)).toBe(false);
		expect(
			hasCustomAdvancedSettings({ ...defaults, namingInstructions: "  " }),
		).toBe(false);
		expect(hasCustomAdvancedSettings(null)).toBe(false);
	});

	test("is true for any one custom value", () => {
		for (const custom of [
			{ branchPrefixMode: "custom", branchPrefixCustom: "eks" },
			{ branchPrefixMode: "none" },
			{ namingInstructions: "Use ticket ids" },
			{ worktreeBaseDir: "/tmp/scratch-worktrees" },
			{ sparseCheckoutPaths: ["apps/web"] },
		]) {
			expect(hasCustomAdvancedSettings({ ...defaults, ...custom })).toBe(true);
		}
	});
});

describe("advancedOpensByDefault", () => {
	const closed = { project: defaults, searchQuery: "", focusField: null };

	test("stays closed with defaults, no search and no deep link", () => {
		expect(advancedOpensByDefault(closed)).toBe(false);
	});

	test("opens for a custom value", () => {
		expect(
			advancedOpensByDefault({
				...closed,
				project: { ...defaults, sparseCheckoutPaths: ["docs"] },
			}),
		).toBe(true);
	});

	test("opens when settings search matches one of its fields", () => {
		for (const query of [
			"sparse",
			"worktree location",
			"branch prefix",
			"naming instructions",
		]) {
			expect(advancedOpensByDefault({ ...closed, searchQuery: query })).toBe(
				true,
			);
		}
		expect(advancedOpensByDefault({ ...closed, searchQuery: "rename" })).toBe(
			false,
		);
	});

	test("opens for a deep link into it", () => {
		expect(
			advancedOpensByDefault({ ...closed, focusField: "naming-instructions" }),
		).toBe(true);
	});
});
