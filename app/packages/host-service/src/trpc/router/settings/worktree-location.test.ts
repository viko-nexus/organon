import { Database } from "bun:sqlite";
import { describe, expect, it } from "bun:test";
import { resolve } from "node:path";
import { drizzle } from "drizzle-orm/bun-sqlite";
import { migrate } from "drizzle-orm/bun-sqlite/migrator";
import type { HostDb } from "../../../db";
import * as schema from "../../../db/schema";
import { getHostWorktreeBaseDir } from "./worktree-location";

const MIGRATIONS_FOLDER = resolve(import.meta.dir, "../../../../drizzle");

describe("getHostWorktreeBaseDir", () => {
	it("keeps a row another process wrote after the first read", () => {
		const sqlite = new Database(":memory:");
		const db = drizzle(sqlite, { schema });
		migrate(db, { migrationsFolder: MIGRATIONS_FOLDER });
		// The first read finds nothing; the row lands before the insert, as when
		// the Rust front door writes it in between.
		let reads = 0;
		const racing = new Proxy(db, {
			get(target, key, receiver) {
				if (key === "select") {
					return (...args: unknown[]) => {
						reads += 1;
						if (reads === 1) {
							sqlite.run(
								"insert into host_settings (id, worktree_base_dir) values (1, '/elsewhere')",
							);
							return {
								from: () => ({ where: () => ({ get: () => undefined }) }),
							};
						}
						return Reflect.apply(target.select, target, args);
					};
				}
				return Reflect.get(target, key, receiver);
			},
		});

		expect(getHostWorktreeBaseDir({ db: racing as unknown as HostDb })).toBe(
			"/elsewhere",
		);
	});
});
