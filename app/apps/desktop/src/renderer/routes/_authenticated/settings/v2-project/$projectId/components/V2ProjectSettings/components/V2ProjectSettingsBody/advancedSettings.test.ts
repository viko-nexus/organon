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

	test("a branch prefix counts only when it differs from the host default", () => {
		const hostNone = { mode: "none", customPrefix: null };
		const hostGithub = { mode: "github", customPrefix: null };
		const hostEks = { mode: "custom", customPrefix: "eks" };
		const prefix = (mode: string | null, custom: string | null = null) => ({
			...defaults,
			branchPrefixMode: mode,
			branchPrefixCustom: custom,
		});
		// null uses the host default.
		expect(hasCustomAdvancedSettings(prefix(null), hostGithub)).toBe(false);
		// "none" under a host that never set one changes nothing.
		expect(hasCustomAdvancedSettings(prefix("none"), hostNone)).toBe(false);
		expect(hasCustomAdvancedSettings(prefix("none"))).toBe(false);
		// "none" under a host prefix turns the prefix off: custom.
		expect(hasCustomAdvancedSettings(prefix("none"), hostGithub)).toBe(true);
		expect(hasCustomAdvancedSettings(prefix("github"), hostGithub)).toBe(false);
		expect(hasCustomAdvancedSettings(prefix("custom", "eks"), hostEks)).toBe(
			false,
		);
		expect(hasCustomAdvancedSettings(prefix("custom", "abc"), hostEks)).toBe(
			true,
		);
		expect(hasCustomAdvancedSettings(prefix("author"), hostNone)).toBe(true);
	});

	test("is true for any one custom value", () => {
		for (const custom of [
			{ branchPrefixMode: "custom", branchPrefixCustom: "eks" },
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
