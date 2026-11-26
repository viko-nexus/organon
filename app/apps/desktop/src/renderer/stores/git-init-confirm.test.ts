import { describe, expect, it } from "bun:test";
import { useGitInitConfirmStore } from "./git-init-confirm";

// Regression test for #6666: on routes that never mounted GitInitConfirmDialog
// (onboarding, File→Open Folder outside the dashboard), request() pended
// forever and left the caller's busy state locked.
describe("useGitInitConfirmStore", () => {
	it("resolves false instead of pending forever when no dialog is mounted", async () => {
		const result = await Promise.race([
			useGitInitConfirmStore.getState().request("/tmp/not-a-repo"),
			new Promise((resolve) => setTimeout(() => resolve("pending"), 250)),
		]);
		expect(result).toEqual({ kind: "cancel" });
		expect(useGitInitConfirmStore.getState().isOpen).toBe(false);
	});

	it("opens and settles via resolve() while a dialog is mounted", async () => {
		const unregister = useGitInitConfirmStore.getState().registerConsumer();
		try {
			const pending = useGitInitConfirmStore.getState().request("/tmp/repo");
			expect(useGitInitConfirmStore.getState().isOpen).toBe(true);
			expect(useGitInitConfirmStore.getState().repoPath).toBe("/tmp/repo");
			useGitInitConfirmStore.getState().resolve({ kind: "openFolder" });
			expect(await pending).toEqual({ kind: "openFolder" });
			expect(useGitInitConfirmStore.getState().isOpen).toBe(false);
		} finally {
			unregister();
		}
	});

	it("falls back to auto-resolving once the last dialog unmounts", async () => {
		const unregister = useGitInitConfirmStore.getState().registerConsumer();
		unregister();
		const result = await Promise.race([
			useGitInitConfirmStore.getState().request("/tmp/not-a-repo"),
			new Promise((resolve) => setTimeout(() => resolve("pending"), 250)),
		]);
		expect(result).toEqual({ kind: "cancel" });
	});

	it("settles a pending request with false when the last dialog unmounts", async () => {
		const unregister = useGitInitConfirmStore.getState().registerConsumer();
		const pending = useGitInitConfirmStore.getState().request("/tmp/repo");
		expect(useGitInitConfirmStore.getState().isOpen).toBe(true);
		unregister();
		expect(await pending).toEqual({ kind: "cancel" });
		expect(useGitInitConfirmStore.getState().isOpen).toBe(false);
		expect(useGitInitConfirmStore.getState().repoPath).toBeNull();
	});

	it("passes the repositories found inside the folder to the dialog and back", async () => {
		const unregister = useGitInitConfirmStore.getState().registerConsumer();
		try {
			const pending = useGitInitConfirmStore
				.getState()
				.request("/tmp/group", ["/tmp/group/a", "/tmp/group/b"]);
			expect(useGitInitConfirmStore.getState().childRepoPaths).toEqual([
				"/tmp/group/a",
				"/tmp/group/b",
			]);
			useGitInitConfirmStore
				.getState()
				.resolve({ kind: "importRepos", repoPaths: ["/tmp/group/b"] });
			expect(await pending).toEqual({
				kind: "importRepos",
				repoPaths: ["/tmp/group/b"],
			});
			expect(useGitInitConfirmStore.getState().childRepoPaths).toEqual([]);
		} finally {
			unregister();
		}
	});
});
