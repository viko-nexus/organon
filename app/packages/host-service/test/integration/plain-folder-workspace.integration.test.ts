import { expect, test } from "bun:test";
import { existsSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { cloudFlows } from "../helpers/cloud-fakes";
import { createTestHost } from "../helpers/createTestHost";

test("a new workspace on a folder without git opens as its local workspace", async () => {
	const host = await createTestHost({
		apiOverrides: cloudFlows.workspaceCreateOk(),
	});
	const folder = mkdtempSync(join(tmpdir(), "plain-folder-create-"));
	try {
		const project = await host.trpc.project.create.mutate({
			name: "notes",
			mode: { kind: "folder", path: folder },
		});

		const result = await host.trpc.workspaces.create.mutate({
			projectId: project.projectId,
			name: "notes",
		});

		expect(result.workspace).toMatchObject({ type: "local", branch: null });
		expect(existsSync(join(folder, ".git"))).toBe(false);
	} finally {
		await host.dispose();
		rmSync(folder, { recursive: true, force: true });
	}
});
