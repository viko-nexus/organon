import { Database } from "bun:sqlite";
import { afterEach, beforeEach, describe, expect, it } from "bun:test";
import { chmodSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { drizzle } from "drizzle-orm/bun-sqlite";
import { migrate } from "drizzle-orm/bun-sqlite/migrator";
import type { HostDb } from "../db";
import * as schema from "../db/schema";
import {
	initTerminalBaseEnv,
	resetTerminalBaseEnvForTests,
} from "../terminal/env";
import { setDefaultAccountSelection } from "../trpc/router/usage/default-account";
import {
	buildChatAgentEnv,
	chatSelectionScope,
	gatewayModelConfig,
} from "./agentEnv";

const MIGRATIONS_FOLDER = resolve(import.meta.dir, "../../drizzle");
const PERSONAL = "00000000-0000-0000-0000-0000000000c1";

function createTestDb(): HostDb {
	const db = drizzle(new Database(":memory:"), { schema });
	migrate(db, { migrationsFolder: MIGRATIONS_FOLDER });
	return db as unknown as HostDb;
}

describe("buildChatAgentEnv", () => {
	// setDefaultAccountSelection publishes pointer files under ORGANON_HOME_DIR.
	let previousHome: string | undefined;
	let home = "";
	const defaultDir = tmpdir();

	beforeEach(() => {
		previousHome = process.env.ORGANON_HOME_DIR;
		home = mkdtempSync(join(tmpdir(), "chat-agent-env-"));
		process.env.ORGANON_HOME_DIR = home;
		initTerminalBaseEnv({ PATH: "/usr/bin", ANTHROPIC_API_KEY: "sk-ambient" });
	});

	afterEach(() => {
		if (previousHome === undefined) delete process.env.ORGANON_HOME_DIR;
		else process.env.ORGANON_HOME_DIR = previousHome;
		rmSync(home, { recursive: true, force: true });
		resetTerminalBaseEnvForTests();
	});

	function seed(db: HostDb) {
		setDefaultAccountSelection(db, "claude", defaultDir);
		db.insert(schema.hostAgentConfigs)
			.values({
				id: PERSONAL,
				presetId: "custom",
				label: "Claude (personal)",
				command: "claude",
				argsJson: "[]",
				promptTransport: "argv",
				promptArgsJson: "[]",
				envJson: JSON.stringify({
					CLAUDE_CONFIG_DIR: "/profiles/personal",
					ANTHROPIC_API_KEY: "sk-own",
				}),
				displayOrder: 1,
			})
			.run();
	}

	const build = (db: HostDb, agentConfigId?: string, presetId = "claude") =>
		buildChatAgentEnv({
			db,
			cwd: home,
			workspaceId: "missing-workspace",
			presetId,
			...(agentConfigId ? { agentConfigId } : {}),
		});

	it("runs a chat without an agent config on the default account", async () => {
		const db = createTestDb();
		seed(db);
		const env = await build(db);
		expect(env.CLAUDE_CONFIG_DIR).toBe(defaultDir);
		expect(env.ANTHROPIC_API_KEY).toBeUndefined();
	});

	it("lets the chat's agent config env beat the default account", async () => {
		const db = createTestDb();
		seed(db);
		const env = await build(db, PERSONAL);
		expect(env.CLAUDE_CONFIG_DIR).toBe("/profiles/personal");
		expect(env.ORGANON_DEFAULT_CLAUDE_CONFIG_DIR).toBe(defaultDir);
		expect(env.ANTHROPIC_API_KEY).toBe("sk-own");
	});

	it("falls back to the default account when the config is gone", async () => {
		const db = createTestDb();
		seed(db);
		const env = await build(db, "00000000-0000-0000-0000-0000000000ff");
		expect(env.CLAUDE_CONFIG_DIR).toBe(defaultDir);
	});

	it("ignores a config that now runs another CLI", async () => {
		const db = createTestDb();
		seed(db);
		const env = await build(db, PERSONAL, "codex");
		expect(env.CLAUDE_CONFIG_DIR).toBe(defaultDir);
		expect(env.ANTHROPIC_API_KEY).toBeUndefined();
	});
});

describe("chatSelectionScope", () => {
	const config = (id: string, env: Record<string, string>) => ({
		id,
		presetId: "claude",
		label: id,
		command: "claude",
		argsJson: "[]",
		promptTransport: "argv" as const,
		promptArgsJson: "[]",
		envJson: JSON.stringify(env),
		displayOrder: 1,
	});

	it("gives a config with its own env its own picks, and shares the rest", () => {
		const db = createTestDb();
		db.insert(schema.hostAgentConfigs)
			.values([
				config("routed", { ANTHROPIC_BASE_URL: "http://127.0.0.1:20128" }),
				config("plain", {}),
			])
			.run();
		expect(chatSelectionScope(db, "claude-acp", "routed")).toBe(
			"claude-acp@routed",
		);
		expect(chatSelectionScope(db, "claude-acp", "plain")).toBe("claude-acp");
		expect(chatSelectionScope(db, "claude-acp", "deleted")).toBe("claude-acp");
		expect(chatSelectionScope(db, "claude-acp", null)).toBe("claude-acp");
	});
});

describe("gatewayModelConfig", () => {
	const answering = (body: unknown, status = 200) => {
		const calls: { url: string; auth: string | undefined }[] = [];
		const fetchModels = (async (url: string, init?: RequestInit) => {
			calls.push({
				url,
				auth: (init?.headers as Record<string, string>)?.authorization,
			});
			return new Response(JSON.stringify(body), { status });
		}) as unknown as typeof fetch;
		return { calls, fetchModels };
	};

	it("asks a custom provider's gateway with its keychain key, not the placeholder", async () => {
		const { calls, fetchModels } = answering({ data: [{ id: "m-1" }] });
		const accounts: string[] = [];
		await gatewayModelConfig(
			{
				ANTHROPIC_BASE_URL: "https://custom.test",
				ANTHROPIC_AUTH_TOKEN: "organon-keychain",
				ORGANON_PROVIDER_KEY: "acct-1",
			},
			fetchModels,
			Date.now,
			async (account) => {
				accounts.push(account);
				return "sk-real";
			},
		);
		expect(accounts).toEqual(["acct-1"]);
		expect(calls).toEqual([
			{ url: "https://custom.test/v1/models", auth: "Bearer sk-real" },
		]);
	});

	it("reads the key with the fake security that ORGANON_SECURITY_BIN names", async () => {
		const dir = mkdtempSync(join(tmpdir(), "fake-security-"));
		const fake = join(dir, "security");
		writeFileSync(fake, `#!/bin/sh\n[ "$5" = acct-fake ] && echo sk-fake\n`);
		chmodSync(fake, 0o755);
		const saved = process.env.ORGANON_SECURITY_BIN;
		process.env.ORGANON_SECURITY_BIN = fake;
		try {
			const { calls, fetchModels } = answering({ data: [{ id: "m-1" }] });
			await gatewayModelConfig(
				{
					ANTHROPIC_BASE_URL: "https://fake-security.test",
					ORGANON_PROVIDER_KEY: "acct-fake",
				},
				fetchModels,
			);
			expect(calls[0]?.auth).toBe("Bearer sk-fake");
		} finally {
			if (saved === undefined) delete process.env.ORGANON_SECURITY_BIN;
			else process.env.ORGANON_SECURITY_BIN = saved;
			rmSync(dir, { recursive: true, force: true });
		}
	});

	it("never reads a provider key for a plain-http gateway off this Mac", async () => {
		const { calls, fetchModels } = answering({ data: [{ id: "m-1" }] });
		let read = false;
		await gatewayModelConfig(
			{
				ANTHROPIC_BASE_URL: "http://remote.test",
				ORGANON_PROVIDER_KEY: "acct-1",
			},
			fetchModels,
			Date.now,
			async () => {
				read = true;
				return "sk-real";
			},
		);
		expect(read).toBe(false);
		expect(calls[0]?.auth).toBeUndefined();
	});

	it("lists a gateway's models as claude-agent-acp's allowlist, once per ten minutes", async () => {
		const { calls, fetchModels } = answering({
			data: [{ id: "cc/claude-opus-4-8" }, { id: "codex" }, { id: "" }, {}],
		});
		const env = {
			ANTHROPIC_BASE_URL: "http://gateway.test/",
			ANTHROPIC_AUTH_TOKEN: "t-1",
		};
		let clock = 1_000;
		const config = await gatewayModelConfig(env, fetchModels, () => clock);
		expect(JSON.parse(config ?? "null")).toEqual({
			availableModels: ["cc/claude-opus-4-8", "codex"],
		});
		expect(calls).toEqual([
			{ url: "http://gateway.test/v1/models", auth: "Bearer t-1" },
		]);
		clock += 60_000;
		await gatewayModelConfig(env, fetchModels, () => clock);
		expect(calls).toHaveLength(1);
		clock += 10 * 60_000;
		await gatewayModelConfig(env, fetchModels, () => clock);
		expect(calls).toHaveLength(2);
	});

	it("keeps Claude's list without a gateway, with an allowlist set, or on a refusal", async () => {
		const { calls, fetchModels } = answering({ error: "no" }, 401);
		expect(await gatewayModelConfig({}, fetchModels)).toBeNull();
		expect(
			await gatewayModelConfig(
				{ ANTHROPIC_BASE_URL: "http://a.test", CLAUDE_MODEL_CONFIG: "{}" },
				fetchModels,
			),
		).toBeNull();
		const refused = { ANTHROPIC_BASE_URL: "http://refused.test" };
		let clock = 1_000;
		expect(
			await gatewayModelConfig(refused, fetchModels, () => clock),
		).toBeNull();
		// A refusal is kept for 30 s, so chat starts do not each wait on it.
		clock += 10_000;
		expect(
			await gatewayModelConfig(refused, fetchModels, () => clock),
		).toBeNull();
		expect(calls).toHaveLength(1);
		clock += 30_000;
		await gatewayModelConfig(refused, fetchModels, () => clock);
		expect(calls).toHaveLength(2);
	});
});
