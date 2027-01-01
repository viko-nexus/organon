import { afterAll, describe, expect, test } from "bun:test";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { buildTree, routeCommand } from "@organon/cli-framework";

const previousHome = process.env.ORGANON_HOME_DIR;
const home = mkdtempSync(join(tmpdir(), "organon-ws-archive-"));
process.env.ORGANON_HOME_DIR = home;

const { default: archiveCommand } = await import("./command");
const { default: workspacesMeta } = await import("../meta");

afterAll(() => {
	if (previousHome === undefined) delete process.env.ORGANON_HOME_DIR;
	else process.env.ORGANON_HOME_DIR = previousHome;
	rmSync(home, { recursive: true, force: true });
});

describe("workspaces archive", () => {
	test("delete still routes to archive", () => {
		const { root, commandMap } = buildTree(
			[{ path: ["workspaces"], ...workspacesMeta }],
			[{ path: ["workspaces", "archive"], command: archiveCommand as never }],
		);

		for (const group of ["workspaces", "ws"]) {
			const routed = routeCommand(root, [group, "delete", "ws-1"]);
			expect(routed.commandPath).toEqual(["workspaces", "archive"]);
			expect(routed.remainingArgs).toEqual(["ws-1"]);
		}
		expect(commandMap.get("workspaces/archive")).toBe(archiveCommand as never);
	});
});
