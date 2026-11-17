import { afterAll, describe, expect, test } from "bun:test";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { CliContext } from "../../lib/command";

const originalOrganonHomeDir = process.env.ORGANON_HOME_DIR;
const originalOrganonOrganizationId = process.env.ORGANON_ORGANIZATION_ID;
const tempHome = mkdtempSync(join(tmpdir(), "organon-cli-start-"));
process.env.ORGANON_HOME_DIR = tempHome;
// start/command.ts falls back to this env var when --org is omitted; a
// value left over from the outer shell would make org resolution fail
// before the manifest check under test ever runs.
delete process.env.ORGANON_ORGANIZATION_ID;

const { readManifest, writeManifest } = await import("../../lib/host/manifest");
const startCommand = (await import("./command")).default;

afterAll(() => {
	if (originalOrganonHomeDir === undefined) {
		delete process.env.ORGANON_HOME_DIR;
	} else {
		process.env.ORGANON_HOME_DIR = originalOrganonHomeDir;
	}
	if (originalOrganonOrganizationId === undefined) {
		delete process.env.ORGANON_ORGANIZATION_ID;
	} else {
		process.env.ORGANON_ORGANIZATION_ID = originalOrganonOrganizationId;
	}
	rmSync(tempHome, { recursive: true, force: true });
});

const ORG = { id: "org-1", slug: "org-1", name: "Palette" };

function makeCtx(): CliContext {
	return {
		api: {
			user: { myOrganizations: { query: async () => [ORG] } },
		},
		config: {},
		bearer: "bearer-token",
		authSource: "apiKey",
	} as unknown as CliContext;
}

type Result = { data: Record<string, unknown>; message?: string };

function run(): Promise<Result> {
	return startCommand.run({
		ctx: makeCtx(),
		args: {},
		options: {
			daemon: undefined,
			autoUpdate: undefined,
			port: undefined,
			org: undefined,
		},
		signal: new AbortController().signal,
	} as never) as Promise<Result>;
}

describe("organon start manifest liveness", () => {
	// "Already running" for a manifest whose pid genuinely runs the host
	// binary (live pid, command matches) is covered at the unit level in
	// lib/host/manifest-liveness.test.ts, with the identity check
	// dependency-injected instead of relying on a real spawned process and
	// `ps` — matching a genuine `organon-host` process portably from a test
	// fixture isn't reliable across environments.

	test("stale manifest with a dead pid is cleaned up and a fresh start is attempted", async () => {
		writeManifest({
			pid: 999_999,
			endpoint: "http://127.0.0.1:19995",
			authToken: "secret",
			startedAt: Date.now(),
			organizationId: ORG.id,
		});

		// No organon-host binary is installed in this test environment, so a
		// genuine spawn attempt fails — proof the "already running" branch was
		// not taken.
		await expect(run()).rejects.toThrow();
		expect(readManifest(ORG.id)).toBeNull();
	});

	test("stale manifest with a live pid belonging to a different process (pid reuse) is cleaned up and a fresh start is attempted", async () => {
		// Reproduces the bug report: a live pid alone must not be trusted as
		// evidence the manifest still describes the host service.
		writeManifest({
			pid: process.pid,
			endpoint: "http://127.0.0.1:19996",
			authToken: "secret",
			startedAt: Date.now(),
			organizationId: ORG.id,
		});

		await expect(run()).rejects.toThrow();
		expect(readManifest(ORG.id)).toBeNull();
	});
});
