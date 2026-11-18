import { Database } from "bun:sqlite";
import {
	copyFileSync,
	mkdirSync,
	mkdtempSync,
	readFileSync,
	rmSync,
	writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { runMigrations } from "@organon/shared/sqlite-migrations";
import { type BunSQLiteDatabase, drizzle } from "drizzle-orm/bun-sqlite";

const MIGRATIONS = join(
	import.meta.dir,
	"../../../../../../packages/local-db/drizzle",
);

// bun:sqlite cannot register the app's uuid_* SQL functions, so the
// migrations that call them are left out.
function copyMigrationsBunCanRun(target: string): void {
	const journal = JSON.parse(
		readFileSync(join(MIGRATIONS, "meta/_journal.json"), "utf8"),
	) as { entries: { tag: string }[] };
	const sqlOf = (tag: string) => join(MIGRATIONS, `${tag}.sql`);
	journal.entries = journal.entries.filter(
		({ tag }) => !readFileSync(sqlOf(tag), "utf8").includes("uuid_"),
	);
	mkdirSync(join(target, "meta"), { recursive: true });
	for (const { tag } of journal.entries) {
		copyFileSync(sqlOf(tag), join(target, `${tag}.sql`));
	}
	writeFileSync(join(target, "meta/_journal.json"), JSON.stringify(journal));
}

/** An in-memory local.db with the shipped migrations applied. */
export function createTestLocalDb(): {
	db: BunSQLiteDatabase;
	sqlite: Database;
} {
	const scratch = mkdtempSync(join(tmpdir(), "local-db-test-"));
	try {
		copyMigrationsBunCanRun(scratch);
		const sqlite = new Database(":memory:");
		const db = drizzle(sqlite);
		runMigrations(db, scratch);
		return { db, sqlite };
	} finally {
		rmSync(scratch, { recursive: true, force: true });
	}
}
