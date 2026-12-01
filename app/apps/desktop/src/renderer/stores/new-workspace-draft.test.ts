import { expect, test } from "bun:test";
import { useNewWorkspaceDraftStore } from "./new-workspace-draft";

test("a new draft checks out the project folder (local); a worktree pick is not carried into the next draft", () => {
	const store = useNewWorkspaceDraftStore;
	expect(store.getState().checkout).toBe("local");
	store.getState().updateDraft({ checkout: "worktree" });
	store.getState().resetDraft();
	expect(store.getState().checkout).toBe("local");
});
