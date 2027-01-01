import { describe, expect, test } from "bun:test";
import { withLocalHostService } from "../../../lib/host/test-helpers";
import { workspaceLinks } from "../../../lib/open-url";
import listCommand from "./command";

const HOST_WORKSPACE_ID = "b502bf30-8693-4815-be65-795035e0ce5f";

withLocalHostService("org-1", {
	"workspace.list": () => [
		{
			id: HOST_WORKSPACE_ID,
			name: "ludicrous-candytuft",
			branch: "setup",
			projectId: "proj-1",
			projectName: "Organon",
			tags: [],
		},
	],
});

function invoke(options: { local?: boolean }) {
	return listCommand.run({
		ctx: {
			api: {},
			config: { organizationId: "org-1" },
			bearer: "bearer",
		} as never,
		args: {} as never,
		options: options as never,
		signal: new AbortController().signal,
	}) as Promise<Array<Record<string, unknown>>>;
}

describe("workspaces list", () => {
	test("each host workspace carries its desktop and web links", async () => {
		const [row] = await invoke({ local: true });
		expect(row).toMatchObject({
			id: HOST_WORKSPACE_ID,
			...workspaceLinks(HOST_WORKSPACE_ID),
		});
	});
});
