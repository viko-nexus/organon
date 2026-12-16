import { Database } from "bun:sqlite";
import { describe, expect, it } from "bun:test";
import { resolve } from "node:path";
import { drizzle } from "drizzle-orm/bun-sqlite";
import { migrate } from "drizzle-orm/bun-sqlite/migrator";
import type { HostDb } from "../db";
import * as schema from "../db/schema";
import { agentBriefing, askingMode, claudeRulesMeta } from "./agentBriefing";

const rules = {
	ask: ["Bash(gh pr merge *)", "Bash(*deploy*)", "mcp__vps__execute"],
	deny: ["Edit(./**)"],
};

describe("agentBriefing", () => {
	it("reads an agent's instructions and rules, and refuses damaged ones", () => {
		const db = drizzle(new Database(":memory:"), { schema });
		migrate(db, {
			migrationsFolder: resolve(import.meta.dir, "../../drizzle"),
		});
		const save = (id: string, profile: object) =>
			db
				.insert(schema.agentProfiles)
				.values({
					agentId: id,
					sortOrder: 1,
					agentJson: JSON.stringify({ id, name: id, ...profile }),
					updatedAt: 1,
				})
				.run();
		save("deployer", { instructions: " Ship it. ", rules });
		save("old", {});
		save("bad", { rules: { ask: "all" } });
		const read = (id?: string) => agentBriefing(db as unknown as HostDb, id);
		expect(read("deployer")).toEqual({ instructions: "Ship it.", rules });
		for (const id of ["old", "gone", undefined]) {
			expect(read(id)).toEqual({ instructions: "", rules: null });
		}
		expect(() => read("bad")).toThrow();
	});

	it("gives Claude each command rule as the rtk hook rewrites it too", () => {
		expect(claudeRulesMeta(null)).toEqual({});
		expect(
			claudeRulesMeta(rules).claudeCode?.options.settings.permissions,
		).toEqual({
			ask: [
				"Bash(gh pr merge *)",
				"Bash(rtk gh pr merge *)",
				"Bash(rtk * gh pr merge *)",
				"Bash(*deploy*)",
				"mcp__vps__execute",
			],
			deny: ["Edit(./**)"],
		});
	});

	it("holds other providers to the mode that asks, or refuses them", () => {
		expect(askingMode("opencode-acp", null)).toBeUndefined();
		expect(askingMode("claude-acp", rules)).toBeUndefined();
		expect(askingMode("codex-acp", rules)).toBe("read-only");
		expect(askingMode("agy-acp", rules)).toBe("default");
		expect(() => askingMode("opencode-acp", rules)).toThrow("rules");
	});
});
