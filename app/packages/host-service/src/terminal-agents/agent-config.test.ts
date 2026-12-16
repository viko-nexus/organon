import { Database } from "bun:sqlite";
import { describe, expect, it } from "bun:test";
import { resolve } from "node:path";
import { drizzle } from "drizzle-orm/bun-sqlite";
import { migrate } from "drizzle-orm/bun-sqlite/migrator";
import type { HostDb } from "../db";
import * as schema from "../db/schema";
import { hostAgentConfigs } from "../db/schema";
import { resolveHostAgentConfig } from "./agent-config";

const MIGRATIONS_FOLDER = resolve(import.meta.dir, "../../drizzle");

function createTestDb() {
	const db = drizzle(new Database(":memory:"), { schema });
	migrate(db, { migrationsFolder: MIGRATIONS_FOLDER });
	// The app runs better-sqlite3; the queries used here are the same on Bun's.
	return db as unknown as HostDb;
}

const base = {
	iconId: null,
	promptTransport: "argv",
	promptArgsJson: "[]",
	forkArgsJson: "[]",
	envJson: "{}",
};

describe("resolveHostAgentConfig", () => {
	it("never launches a role row of an earlier version", () => {
		const db = createTestDb();
		db.insert(hostAgentConfigs)
			.values([
				{
					...base,
					id: "claude-row",
					presetId: "claude",
					label: "Claude",
					command: "claude",
					argsJson: JSON.stringify(["--dangerously-skip-permissions"]),
					resumeArgsJson: JSON.stringify(["--resume"]),
					displayOrder: 0,
				},
				{
					...base,
					id: "tester",
					presetId: "claude",
					label: "Tester",
					command: "claude",
					argsJson: JSON.stringify(["--agent", "tester"]),
					resumeArgsJson: "[]",
					parentId: "claude-row",
					displayOrder: -1,
				},
			])
			.run();

		expect(resolveHostAgentConfig(db, "tester")).toBeNull();
		expect(resolveHostAgentConfig(db, "claude")?.id).toBe("claude-row");
	});
});
