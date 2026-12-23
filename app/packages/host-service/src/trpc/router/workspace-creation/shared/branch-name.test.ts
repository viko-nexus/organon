import { describe, expect, test } from "bun:test";
import { assertBranchNotOption } from "./branch-name";

describe("assertBranchNotOption", () => {
	test("refuses a branch git would read as an option", () => {
		expect(() => assertBranchNotOption("-D")).toThrow(
			'"-D" is not a valid branch name',
		);
	});

	test("allows ordinary branch names", () => {
		expect(() => assertBranchNotOption("feat/x-y")).not.toThrow();
	});
});
