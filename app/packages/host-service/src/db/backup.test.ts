import { Database } from "bun:sqlite";
import { afterEach, describe, expect, test } from "bun:test";
import { mkdtempSync, readdirSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { backUpDatabase } from "./backup";

describe("backUpDatabase", () => {
	const dirs: string[] = [];
	afterEach(() => {
		for (const dir of dirs.splice(0))
			rmSync(dir, { recursive: true, force: true });
	});

	test("copies the database beside it and keeps the newest three", () => {
		const dir = mkdtempSync(join(tmpdir(), "host-backup-"));
		dirs.push(dir);
		const dbPath = join(dir, "host.db");
		const sqlite = new Database(dbPath);
		sqlite.exec("CREATE TABLE t (id INTEGER); INSERT INTO t VALUES (7);");
		const vacuumInto = (target: string) =>
			sqlite.prepare("VACUUM INTO ?").run(target);
		for (const now of [1_000, 2_000, 3_000, 4_000]) {
			backUpDatabase(dbPath, vacuumInto, now);
		}
		expect(readdirSync(join(dir, "backups")).sort()).toEqual([
			"host-2000.db",
			"host-3000.db",
			"host-4000.db",
		]);
		const copy = new Database(join(dir, "backups/host-4000.db"));
		expect(copy.query("SELECT id FROM t").get()).toEqual({ id: 7 });
	});

	test("a failed copy leaves no file behind", () => {
		const dir = mkdtempSync(join(tmpdir(), "host-backup-"));
		dirs.push(dir);
		expect(() =>
			backUpDatabase(join(dir, "host.db"), () => {
				throw new Error("disk full");
			}),
		).toThrow("disk full");
		expect(readdirSync(join(dir, "backups"))).toEqual([]);
	});
});
