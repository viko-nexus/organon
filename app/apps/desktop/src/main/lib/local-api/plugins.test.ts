import { afterAll, beforeAll, expect, spyOn, test } from "bun:test";
import fs from "node:fs";
import type { Server } from "node:http";
import type { AddressInfo } from "node:net";
import os from "node:os";
import path from "node:path";
import { skillsRoot } from "@organon/agent-setup";
import { createTRPCClient, httpBatchLink } from "@trpc/client";
import superjson from "superjson";
import { createLocalIdentity } from "./identity";
import { createPluginProcedures } from "./plugins";
import { startLocalApiServer } from "./server";

const saved = {
	HOME: process.env.HOME,
	ORGANON_HOME_DIR: process.env.ORGANON_HOME_DIR,
};
const home = fs.mkdtempSync(path.join(os.tmpdir(), "local-api-plugins-"));
const ledger = path.join(home, ".organon", "plugins", "installed_plugins.json");
const identity = createLocalIdentity();
let server: Server;
let homedir: ReturnType<typeof spyOn>;
// biome-ignore lint/suspicious/noExplicitAny: the local router has no static type
let api: any;

beforeAll(async () => {
	// agent-setup writes ~/.claude.json, ~/.codex and ~/.agents: all of them go to a throwaway
	// HOME. Bun caches os.homedir(), so it is replaced, and agent-setup is checked to see it.
	process.env.HOME = home;
	process.env.ORGANON_HOME_DIR = path.join(home, ".organon");
	homedir = spyOn(os, "homedir").mockReturnValue(home);
	expect(skillsRoot()).toBe(path.join(home, ".agents", "skills"));
	server = await startLocalApiServer(
		identity,
		"http://127.0.0.1:0",
		() => {},
		createPluginProcedures(),
	);
	const port = (server.address() as AddressInfo).port;
	api = createTRPCClient({
		links: [
			httpBatchLink({
				url: `http://127.0.0.1:${port}/api/trpc`,
				transformer: superjson,
				headers: { authorization: `Bearer ${identity.token}` },
			}),
		],
	});
});

afterAll(() => {
	server?.close();
	homedir?.mockRestore();
	for (const [key, value] of Object.entries(saved)) {
		if (value === undefined) delete process.env[key];
		else process.env[key] = value;
	}
	fs.rmSync(home, { recursive: true, force: true });
});

function seed(plugins: object[]): void {
	fs.mkdirSync(path.dirname(ledger), { recursive: true });
	fs.writeFileSync(ledger, JSON.stringify({ version: 1, plugins }));
}

function entry(name: string, marketplace: string) {
	return {
		name,
		marketplace,
		version: "1.0.0",
		installedAt: "2026-01-01T00:00:00.000Z",
		enabled: true,
	};
}

function installed() {
	return JSON.parse(fs.readFileSync(ledger, "utf8")).plugins;
}

test("setEnabled and uninstall change the ledger through agent-setup", async () => {
	seed([entry("alpha", "m1")]);
	expect(
		await api.plugins.setEnabled.mutate({ name: "alpha", enabled: false }),
	).toEqual({ name: "alpha", marketplace: "m1", enabled: false });
	expect(installed()[0].enabled).toBe(false);

	expect(
		await api.plugins.uninstall.mutate({ name: "alpha", marketplace: "m1" }),
	).toEqual({ name: "alpha", marketplace: "m1", version: "1.0.0" });
	expect(installed()).toEqual([]);
});

test("a plugin error carries its code for the CLI's hint", async () => {
	seed([entry("beta", "m1"), entry("beta", "m2")]);
	const error = await api.plugins.setEnabled
		.mutate({ name: "beta", enabled: true })
		.catch((e: unknown) => e);
	expect(error.message).toBe('"beta" is installed from m1, m2.');
	expect(error.data.pluginError).toEqual({ code: "ambiguous", plugin: "beta" });

	const missing = await api.plugins.uninstall
		.mutate({ name: "gone" })
		.catch((e: unknown) => e);
	expect(missing.message).toBe('"gone" is not installed.');
	expect(missing.data.pluginError.code).toBe("not-installed");

	const refused = await api.plugins.setEnabled
		.mutate({ name: "beta" })
		.catch((e: unknown) => e);
	expect(refused.data.code).toBe("BAD_REQUEST");
});

test("sync runs agent-setup's sync and returns its result", async () => {
	seed([]);
	const result = await api.plugins.sync.mutate();
	expect(result).toMatchObject({ plugins: 0, skills: 0, entries: [] });
});
