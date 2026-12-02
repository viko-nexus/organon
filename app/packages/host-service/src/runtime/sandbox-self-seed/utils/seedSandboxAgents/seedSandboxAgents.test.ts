import { Database } from "bun:sqlite";
import { afterEach, beforeEach, describe, expect, test } from "bun:test";
import { resolve } from "node:path";
import { CLOUD_AGENT_IDS } from "@organon/shared/cloud-agent-launch";
import { drizzle } from "drizzle-orm/bun-sqlite";
import { migrate } from "drizzle-orm/bun-sqlite/migrator";
import type { HostDb } from "../../../../db";
import * as schema from "../../../../db/schema";
import { seedSandboxAgents } from "./seedSandboxAgents";

describe("seedSandboxAgents", () => {
	let sqlite: Database;
	let db: HostDb;

	beforeEach(() => {
		sqlite = new Database(":memory:");
		const testDb = drizzle(sqlite, { schema });
		migrate(testDb, {
			migrationsFolder: resolve(import.meta.dir, "../../../../../drizzle"),
		});
		db = testDb as unknown as HostDb;
	});

	afterEach(() => {
		sqlite.close();
	});

	test("registers every installed agent", () => {
		seedSandboxAgents(db);

		const rows = db.select().from(schema.hostAgentConfigs).all();
		for (const agent of CLOUD_AGENT_IDS) {
			expect(rows.filter((row) => row.presetId === agent)).toHaveLength(1);
		}
	});
});
