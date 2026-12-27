import { expect, test } from "bun:test";
import { useNewWorkspaceProvidersStore } from "./store";

test("the New Workspace provider rows are off until their switch", () => {
	expect(useNewWorkspaceProvidersStore.getInitialState().enabled).toBe(false);
});
