import { mkdirSync } from "node:fs";
import { dirname } from "node:path";
import { runMigrations } from "@organon/shared/sqlite-migrations";
import Database from "better-sqlite3";
import { drizzle } from "drizzle-orm/better-sqlite3";
import { backUpDatabase } from "./backup";
import * as schema from "./schema.ts";

export type HostDb = ReturnType<typeof createDb>;

/** The database, or a transaction on it, for helpers that run inside a caller's lock. */
export type HostDbOrTx =
	| HostDb
	| Parameters<Parameters<HostDb["transaction"]>[0]>[0];

/**
 * `foreign_key_check` rows keyed by `child table → parent table → fk index`,
 * with per-constraint row counts. Rowids are deliberately excluded: a drizzle
 * table rebuild reassigns them, so rowid-level comparison would misread a
 * surviving pre-existing violation as a new one.
 */
function violationCountsByConstraint(
	sqlite: InstanceType<typeof Database>,
): Map<string, number> {
	const rows = sqlite.pragma("foreign_key_check") as {
		table: string;
		parent: string;
		fkid: number;
	}[];
	const counts = new Map<string, number>();
	for (const row of rows) {
		const key = `${row.table}→${row.parent}#${row.fkid}`;
		counts.set(key, (counts.get(key) ?? 0) + 1);
	}
	return counts;
}

export function createDb(dbPath: string, migrationsFolder: string) {
	mkdirSync(dirname(dbPath), { recursive: true });

	const sqlite = new Database(dbPath);
	sqlite.pragma("journal_mode = WAL");
	sqlite.pragma("busy_timeout = 5000");

	const db = drizzle(sqlite, { schema });

	console.error(
		`[host-service:db] Initialized at ${dbPath}, migrations from ${migrationsFolder}`,
	);

	// Migrations run with foreign keys OFF. Drizzle's generated table
	// rebuilds emit `PRAGMA foreign_keys=OFF`, but the runner wraps the whole
	// batch in one transaction where that pragma is a silent no-op — so
	// with FKs on, a rebuild's `DROP TABLE` fires ON DELETE actions into
	// child tables (e.g. nulling terminal_sessions.origin_workspace_id).
	// Disabling at the connection level (outside any transaction) makes the
	// generated SQL behave as written; foreign_key_check then catches any
	// violation a migration actually introduced.
	sqlite.pragma("foreign_keys = OFF");
	// Snapshot violations before migrating, under the write lock: long-lived DBs can carry
	// legacy orphans (e.g. rows written/deleted by connections that never enabled
	// enforcement). Failing startup on those bricks a DB that worked on the
	// previous version — only violations a migration introduces are fatal, and
	// they roll the batch back, as the Rust host's runner does.
	let before = new Map<string, number>();
	// Not drizzle's own migrator: it gates on the highest `created_at` already
	// recorded rather than the set of them, so a migration whose journal `when`
	// sorts below that watermark is skipped silently and stays skipped for the
	// life of the database. That is how machines ended up serving a host.db
	// with no workspace_tags/workspace_tag_settings table (HOST-SERVICE-53/54)
	// and, earlier, no cloud_synced_at/archived_at column.
	// Let a failed migration throw — never serve a half-migrated DB.
	runMigrations(db, migrationsFolder, {
		// The desktop starts the Rust host only once this one is healthy, so this one migrates
		// first and makes the backup the Rust host would make.
		onPending: () => {
			try {
				const target = backUpDatabase(dbPath, (path) =>
					sqlite.prepare("VACUUM INTO ?").run(path),
				);
				console.error(`[host-service:db] Backed up to ${target}`);
			} catch (error) {
				// A failed copy must not stop the host from starting; the migration itself is
				// still all-or-nothing.
				console.error(
					"[host-service:db] Backup before migrating failed:",
					error,
				);
			}
		},
		onLocked: () => {
			before = violationCountsByConstraint(sqlite);
		},
		beforeCommit: () => {
			const introduced = [
				...violationCountsByConstraint(sqlite).entries(),
			].filter(([constraint, count]) => count > (before.get(constraint) ?? 0));
			if (introduced.length > 0) {
				throw new Error(
					`[host-service:db] Migration at ${dbPath} introduced foreign key violation(s): ${JSON.stringify(introduced)}`,
				);
			}
		},
	});
	const after = violationCountsByConstraint(sqlite);
	if (after.size > 0) {
		console.error(
			`[host-service:db] Pre-existing foreign key violation(s) survive at ${dbPath} (not introduced by migration, serving anyway): ${JSON.stringify([...after.entries()])}`,
		);
	}
	sqlite.pragma("foreign_keys = ON");

	return db;
}
