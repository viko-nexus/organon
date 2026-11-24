import { Database } from "bun:sqlite";
import { afterEach, beforeEach, describe, expect, it } from "bun:test";
import { mkdtemp, readFile, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { drizzle } from "drizzle-orm/bun-sqlite";
import { migrate } from "drizzle-orm/bun-sqlite/migrator";
import * as schema from "../../../db/schema";
import type { HostServiceContext } from "../../../types";
import { agentConfigsRouter } from "./agent-configs";
import { rolesRouter } from "./roles";

const MIGRATIONS_FOLDER = resolve(import.meta.dir, "../../../../drizzle");

let claudeDir: string;
let previousClaudeDir: string | undefined;

beforeEach(async () => {
	claudeDir = await mkdtemp(join(tmpdir(), "roles-router-"));
	previousClaudeDir = process.env.CLAUDE_CONFIG_DIR;
	process.env.CLAUDE_CONFIG_DIR = claudeDir;
});

afterEach(async () => {
	if (previousClaudeDir === undefined) delete process.env.CLAUDE_CONFIG_DIR;
	else process.env.CLAUDE_CONFIG_DIR = previousClaudeDir;
	await rm(claudeDir, { recursive: true, force: true });
});

function setup() {
	const db = drizzle(new Database(":memory:"), { schema });
	migrate(db, { migrationsFolder: MIGRATIONS_FOLDER });
	const ctx = { db, isAuthenticated: true } as unknown as HostServiceContext;
	return {
		roles: rolesRouter.createCaller(ctx),
		agents: agentConfigsRouter.createCaller(ctx),
	};
}

async function providerId(
	agents: ReturnType<typeof setup>["agents"],
	presetId: string,
) {
	const provider = (await agents.list()).find(
		(config) => config.presetId === presetId && !config.parentId,
	);
	if (!provider) throw new Error(`no ${presetId} provider`);
	return provider.id;
}

describe("settings.roles", () => {
	it("adopts roles made under a provider as agents", async () => {
		const { roles, agents } = setup();
		const claude = await providerId(agents, "claude");
		await agents.add({
			parentId: claude,
			label: "Business Analyst",
			command: "claude",
			args: ["--agent", "analyst", "--settings", "/x.json"],
			promptTransport: "argv",
			promptArgs: [],
			env: {},
		});

		const list = await roles.list();

		expect(list.supportedPresetIds).toEqual(["claude"]);
		expect(list.roles).toHaveLength(1);
		expect(list.roles[0]).toMatchObject({
			key: "analyst",
			label: "Business Analyst",
			enabled: true,
		});
		expect(list.roles[0]?.providers.map((p) => p.providerId)).toEqual([claude]);
	});

	it("creates an agent on Claude with its files, and refuses other providers", async () => {
		const { roles, agents } = setup();
		const claude = await providerId(agents, "claude");
		const codex = await providerId(agents, "codex");

		const { key } = await roles.create({ label: "Code Reviewer" });

		expect(key).toBe("code-reviewer");
		const row = (await agents.list()).find((c) => c.roleKey === key);
		expect(row).toMatchObject({ parentId: claude, label: "Code Reviewer" });
		expect(row?.roleArgs).toEqual([
			"--agent",
			"code-reviewer",
			"--settings",
			join(claudeDir, "roles", "code-reviewer.settings.json"),
		]);
		expect(
			await readFile(join(claudeDir, "agents", "code-reviewer.md"), "utf8"),
		).toContain("name: code-reviewer\n");
		expect(
			JSON.parse(
				await readFile(
					join(claudeDir, "roles", "code-reviewer.settings.json"),
					"utf8",
				),
			),
		).toEqual({ permissions: {} });

		await expect(
			roles.setProvider({ key, providerId: codex, enabled: true }),
		).rejects.toThrow("cannot run agents yet");
	});

	it("switching an agent off marks its rows, unchecking a provider removes the row", async () => {
		const { roles, agents } = setup();
		const claude = await providerId(agents, "claude");
		const { key } = await roles.create({ label: "Tester" });

		await roles.update({ key, enabled: false, label: "QA" });
		const row = (await agents.list()).find((c) => c.roleKey === key);
		expect(row).toMatchObject({ roleEnabled: false, label: "QA" });

		const after = await roles.setProvider({
			key,
			providerId: claude,
			enabled: false,
		});
		expect(after.roles[0]?.providers).toEqual([]);
		expect((await agents.list()).some((c) => c.roleKey === key)).toBe(false);

		await roles.setProvider({ key, providerId: claude, enabled: true });
		await roles.setProvider({ key, providerId: claude, enabled: true });
		expect((await agents.list()).filter((c) => c.roleKey === key)).toHaveLength(
			1,
		);
	});

	it("running an agent on a provider twice at once adds one row", async () => {
		const { roles, agents } = setup();
		const claude = await providerId(agents, "claude");
		const { key } = await roles.create({ label: "Reviewer" });
		await roles.setProvider({ key, providerId: claude, enabled: false });

		// Both calls pass the first check while the role files are written.
		await Promise.all([
			roles.setProvider({ key, providerId: claude, enabled: true }),
			roles.setProvider({ key, providerId: claude, enabled: true }),
		]);

		expect((await agents.list()).filter((c) => c.roleKey === key)).toHaveLength(
			1,
		);
	});

	it("removing an agent deletes its rows on every provider", async () => {
		const { roles, agents } = setup();
		const { key } = await roles.create({ label: "Deployer" });

		const after = await roles.remove({ key });

		expect(after.roles).toEqual([]);
		expect((await agents.list()).some((c) => c.roleKey === key)).toBe(false);
	});

	it("runs every active agent on a provider at once, skipping inactive and present ones", async () => {
		const { roles, agents } = setup();
		const claude = await providerId(agents, "claude");
		const codex = await providerId(agents, "codex");
		const { key: developer } = await roles.create({ label: "Developer" });
		const { key: tester } = await roles.create({ label: "Tester" });
		const { key: deployer } = await roles.create({ label: "Deployer" });
		await roles.setProvider({
			key: developer,
			providerId: claude,
			enabled: false,
		});
		await roles.setProvider({
			key: deployer,
			providerId: claude,
			enabled: false,
		});
		await roles.update({ key: deployer, enabled: false });

		const after = await roles.runAllOnProvider({ providerId: claude });

		const runsOnClaude = (key: string) =>
			after.roles
				.find((role) => role.key === key)
				?.providers.some((p) => p.providerId === claude);
		expect(runsOnClaude(developer)).toBe(true);
		expect(runsOnClaude(tester)).toBe(true);
		expect(runsOnClaude(deployer)).toBe(false);
		expect(
			(await agents.list()).filter(
				(c) => c.roleKey === tester && c.parentId === claude,
			),
		).toHaveLength(1);

		await expect(roles.runAllOnProvider({ providerId: codex })).rejects.toThrow(
			"cannot run agents yet",
		);
	});
});
