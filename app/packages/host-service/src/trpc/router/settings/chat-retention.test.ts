import { Database } from "bun:sqlite";
import { describe, expect, it } from "bun:test";
import { resolve } from "node:path";
import { drizzle } from "drizzle-orm/bun-sqlite";
import { migrate } from "drizzle-orm/bun-sqlite/migrator";
import type { HostDb } from "../../../db";
import * as schema from "../../../db/schema";
import type { HostServiceContext } from "../../../types";
import {
	CHAT_RETENTION_DEFAULT_DAYS,
	chatRetentionCutoff,
	chatRetentionRouter,
	getChatRetentionDays,
} from "./chat-retention";

const MIGRATIONS_FOLDER = resolve(import.meta.dir, "../../../../drizzle");
const DAY = 24 * 60 * 60 * 1000;

function setup() {
	const db = drizzle(new Database(":memory:"), { schema });
	migrate(db, { migrationsFolder: MIGRATIONS_FOLDER });
	const ctx = { db, isAuthenticated: true } as unknown as HostServiceContext;
	return {
		db: db as unknown as HostDb,
		caller: chatRetentionRouter.createCaller(ctx),
	};
}

describe("chat retention setting", () => {
	it("keeps chats three months by default", async () => {
		const { db, caller } = setup();
		expect(CHAT_RETENTION_DEFAULT_DAYS).toBe(90);
		expect(await caller.get()).toEqual({ days: 90 });
		expect(getChatRetentionDays(db)).toBe(90);
	});

	it("saves another period, or forever", async () => {
		const { db, caller } = setup();
		await caller.set({ days: 365 });
		expect(await caller.get()).toEqual({ days: 365 });
		await caller.set({ days: 0 });
		expect(getChatRetentionDays(db)).toBe(0);
	});

	it("refuses a period it does not offer", async () => {
		const { caller } = setup();
		await expect(caller.set({ days: 7 })).rejects.toThrow();
	});

	it("turns the period into a cutoff, or none when kept forever", () => {
		const now = Date.UTC(2026, 10, 21);
		expect(chatRetentionCutoff(90, now)).toBe(now - 90 * DAY);
		expect(chatRetentionCutoff(0, now)).toBeNull();
	});
});
