import { expect, test } from "bun:test";
import { useNewWorkspaceProvidersStore } from "./store";

test("the New Workspace provider rows are on since their switch", () => {
	expect(useNewWorkspaceProvidersStore.getInitialState().enabled).toBe(true);
});

test("provider rows saved off stay off", () => {
	const merge = useNewWorkspaceProvidersStore.persist.getOptions().merge;
	const merged = merge?.(
		{ enabled: false },
		useNewWorkspaceProvidersStore.getInitialState(),
	) as ReturnType<typeof useNewWorkspaceProvidersStore.getState>;
	expect(merged.enabled).toBe(false);
});
