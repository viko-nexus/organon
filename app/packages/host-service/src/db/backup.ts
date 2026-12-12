import { mkdirSync, readdirSync, renameSync, rmSync } from "node:fs";
import { dirname, join } from "node:path";

const BACKUPS_KEPT = 3;
const BACKUP_NAME = /^host-\d+\.db$/;

/**
 * Copies the database to `backups/host-<ms>.db` beside it before a migration, keeping the
 * newest three, as the Rust host's runner does (app-rs migrate.rs). The copy is written under
 * a `.partial` name first, so one cut short is never taken for the newest backup.
 */
export function backUpDatabase(
	dbPath: string,
	vacuumInto: (target: string) => void,
	now = Date.now(),
): string {
	const dir = join(dirname(dbPath), "backups");
	mkdirSync(dir, { recursive: true });
	const target = join(dir, `host-${now}.db`);
	const partial = `${target}.partial`;
	rmSync(partial, { force: true });
	try {
		vacuumInto(partial);
		renameSync(partial, target);
	} catch (error) {
		rmSync(partial, { force: true });
		throw error;
	}
	const copies = readdirSync(dir)
		.filter((name) => BACKUP_NAME.test(name))
		.sort();
	for (const old of copies.slice(0, -BACKUPS_KEPT)) {
		rmSync(join(dir, old), { force: true });
	}
	return target;
}
