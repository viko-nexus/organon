import { afterEach, beforeEach, describe, expect, it } from "bun:test";
import { mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import {
	defaultRoleFileText,
	defaultRoleSettingsText,
	listClaudeSkills,
	readClaudeRole,
	resetClaudeRole,
	saveClaudeRole,
	seedClaudeRoles,
} from "./claude-roles";
import { CLAUDE_ROLE_DEFAULTS, CLAUDE_ROLE_NAMES } from "./role-defaults";

let dir: string;

beforeEach(async () => {
	dir = await mkdtemp(join(tmpdir(), "claude-roles-"));
});

afterEach(async () => {
	await rm(dir, { recursive: true, force: true });
});

const agentFile = (name: string) => join(dir, "agents", `${name}.md`);
const rulesFile = (name: string) => join(dir, "roles", `${name}.settings.json`);

describe("seedClaudeRoles", () => {
	it("writes every missing default and leaves edited files alone", async () => {
		await mkdir(join(dir, "agents"), { recursive: true });
		await writeFile(agentFile("tester"), "---\nname: tester\n---\nMine\n");

		const written = await seedClaudeRoles(dir);

		expect(written).not.toContain(agentFile("tester"));
		expect(written).toContain(rulesFile("tester"));
		expect(await readFile(agentFile("tester"), "utf8")).toBe(
			"---\nname: tester\n---\nMine\n",
		);
		for (const name of CLAUDE_ROLE_NAMES.filter((n) => n !== "tester")) {
			expect(await readFile(agentFile(name), "utf8")).toBe(
				defaultRoleFileText(name),
			);
		}
		expect(await seedClaudeRoles(dir)).toEqual([]);
	});

	it("upgrades a file still equal to the one roles/install.sh wrote", async () => {
		const legacy = await readFile(
			join(import.meta.dir, "fixtures", "legacy-tester.md"),
			"utf8",
		);
		await mkdir(join(dir, "agents"), { recursive: true });
		await writeFile(agentFile("tester"), legacy);

		await seedClaudeRoles(dir);

		const state = await readClaudeRole(dir, "tester");
		expect(state.skills).toEqual(CLAUDE_ROLE_DEFAULTS.tester.skills);
		expect(state.memory).toBe("local");
		expect(state.customized).toBe(false);
	});
});

describe("readClaudeRole / saveClaudeRole / resetClaudeRole", () => {
	it("marks a saved change as customized and reset puts the default back", async () => {
		await seedClaudeRoles(dir);
		expect((await readClaudeRole(dir, "deployer")).customized).toBe(false);

		const saved = await saveClaudeRole(dir, "deployer", {
			persona: "Only deploy on Fridays.",
			skills: ["server-health-check", "superpowers:brainstorming"],
			memory: "user",
		});
		expect(saved.customized).toBe(true);
		expect(saved.persona).toBe("Only deploy on Fridays.");
		expect(saved.skills).toEqual([
			"server-health-check",
			"superpowers:brainstorming",
		]);
		expect(saved.memory).toBe("user");
		expect(await readFile(agentFile("deployer"), "utf8")).toContain(
			"name: deployer\ndescription: ",
		);

		await writeFile(rulesFile("deployer"), '{"permissions":{}}\n');
		const reset = await resetClaudeRole(dir, "deployer");
		expect(reset.customized).toBe(false);
		expect(await readFile(agentFile("deployer"), "utf8")).toBe(
			defaultRoleFileText("deployer"),
		);
		expect(await readFile(rulesFile("deployer"), "utf8")).toBe(
			defaultRoleSettingsText("deployer"),
		);
	});

	it("saving the default values again is not a customization", async () => {
		await seedClaudeRoles(dir);
		const role = CLAUDE_ROLE_DEFAULTS.product;
		const saved = await saveClaudeRole(dir, "product", {
			persona: `${role.persona}\n\n`,
			skills: role.skills,
			memory: role.memory,
		});
		expect(saved.customized).toBe(false);
	});

	it("creates a custom role without a default and refuses to reset it", async () => {
		const missing = await readClaudeRole(dir, "reviewer");
		expect(missing).toMatchObject({ exists: false, hasDefault: false });

		const saved = await saveClaudeRole(dir, "reviewer", {
			persona: "Review diffs.",
			skills: [],
			memory: "local",
		});
		expect(saved).toMatchObject({ exists: true, customized: false });
		expect(await readFile(agentFile("reviewer"), "utf8")).toContain(
			"name: reviewer\n",
		);
		await expect(resetClaudeRole(dir, "reviewer")).rejects.toThrow();
	});

	it("rejects a name that leaves the agents folder", async () => {
		await expect(readClaudeRole(dir, "../settings")).rejects.toThrow();
	});
});

describe("listClaudeSkills", () => {
	it("lists user skills and the skills of enabled plugins only", async () => {
		await mkdir(join(dir, "skills", "server-health-check"), {
			recursive: true,
		});
		await writeFile(
			join(dir, "skills", "server-health-check", "SKILL.md"),
			"x",
		);
		await mkdir(join(dir, "skills", "not-a-skill"), { recursive: true });
		const on = join(dir, "cache", "superpowers");
		const off = join(dir, "cache", "ecc");
		for (const root of [on, off]) {
			await mkdir(join(root, "skills", "brainstorming"), { recursive: true });
			await writeFile(join(root, "skills", "brainstorming", "SKILL.md"), "x");
		}
		await mkdir(join(dir, "plugins"), { recursive: true });
		await writeFile(
			join(dir, "plugins", "installed_plugins.json"),
			JSON.stringify({
				plugins: {
					"superpowers@dev": [{ installPath: on }],
					"ecc@ecc": [{ installPath: off }],
				},
			}),
		);
		await writeFile(
			join(dir, "settings.json"),
			JSON.stringify({
				enabledPlugins: { "superpowers@dev": true, "ecc@ecc": false },
			}),
		);

		expect(await listClaudeSkills(dir)).toEqual([
			{ name: "server-health-check", source: "user" },
			{ name: "superpowers:brainstorming", source: "plugin" },
		]);
	});
});
