import { expect, test } from "bun:test";
import { isWorktreeMissing } from "./isWorktreeMissing";

const missing = {
	isFetching: false,
	isFetchedAfterMount: true,
	data: { worktreeExists: false },
};

test("a missing worktree stays on its error screen while a refresh runs", () => {
	expect(isWorktreeMissing(missing)).toBe(true);
	expect(isWorktreeMissing({ ...missing, isFetching: true })).toBe(true);
});

test("a stale cached answer from before this mount does not show the error screen", () => {
	expect(
		isWorktreeMissing({
			...missing,
			isFetching: true,
			isFetchedAfterMount: false,
		}),
	).toBe(false);
});

test("a worktree whose repository is gone shows the error screen too", () => {
	expect(
		isWorktreeMissing({
			...missing,
			data: { worktreeExists: true, repositoryMissing: true },
		}),
	).toBe(true);
	expect(
		isWorktreeMissing({
			...missing,
			data: { worktreeExists: true, repositoryMissing: false },
		}),
	).toBe(false);
});
