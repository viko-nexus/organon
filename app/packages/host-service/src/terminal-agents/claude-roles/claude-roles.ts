import { createHash } from "node:crypto";
import { mkdir, readdir, readFile, rename, writeFile } from "node:fs/promises";
import { homedir } from "node:os";
import { basename, dirname, join } from "node:path";
import {
	CLAUDE_ROLE_DEFAULTS,
	CLAUDE_ROLE_NAMES,
	type ClaudeRoleName,
	LEGACY_ROLE_FILE_SHA256,
} from "./role-defaults";
import {
	baseEntries,
	type ClaudeRoleFields,
	parseRoleFile,
	renderRoleFile,
} from "./role-file";

export const ROLE_NAME_PATTERN = /^[a-z0-9][a-z0-9_-]*$/;

export interface ClaudeRoleState extends ClaudeRoleFields {
	name: string;
	/** The agent file exists in the Claude config dir. */
	exists: boolean;
	/** One of the roles Organon ships a default for; only these can reset. */
	hasDefault: boolean;
	/** The agent or rules file differs from the shipped default. */
	customized: boolean;
	agentPath: string;
	/** The rules file the role launches with; null for roles without a default. */
	settingsPath: string | null;
}

export interface ClaudeSkill {
	name: string;
	source: "user" | "plugin";
}

/** Where Claude Code keeps agents and skills: `CLAUDE_CONFIG_DIR` or `~/.claude`. */
export function claudeConfigDir(env: NodeJS.ProcessEnv = process.env): string {
	return env.CLAUDE_CONFIG_DIR?.trim() || join(homedir(), ".claude");
}

function isDefaultRole(name: string): name is ClaudeRoleName {
	return (CLAUDE_ROLE_NAMES as readonly string[]).includes(name);
}

function assertRoleName(name: string): void {
	if (!ROLE_NAME_PATTERN.test(name)) {
		throw new Error(`Invalid role name: ${name}`);
	}
}

function agentPath(configDir: string, name: string): string {
	return join(configDir, "agents", `${name}.md`);
}

function settingsPath(configDir: string, name: string): string {
	return join(configDir, "roles", `${name}.settings.json`);
}

export function defaultRoleFileText(name: ClaudeRoleName): string {
	const role = CLAUDE_ROLE_DEFAULTS[name];
	return renderRoleFile(
		baseEntries({ name, description: role.description, color: role.color }),
		{ persona: role.persona, skills: role.skills, memory: role.memory },
	);
}

export function defaultRoleSettingsText(name: ClaudeRoleName): string {
	return `${JSON.stringify(CLAUDE_ROLE_DEFAULTS[name].settings, null, 2)}\n`;
}

async function readText(path: string): Promise<string | null> {
	try {
		return await readFile(path, "utf8");
	} catch (error) {
		if ((error as NodeJS.ErrnoException).code === "ENOENT") return null;
		throw error;
	}
}

async function writeTextAtomic(path: string, text: string): Promise<void> {
	await mkdir(dirname(path), { recursive: true });
	const temp = join(dirname(path), `.${basename(path)}.${process.pid}.tmp`);
	await writeFile(temp, text, { encoding: "utf8", mode: 0o644 });
	await rename(temp, path);
}

function sha256(text: string): string {
	return createHash("sha256").update(text).digest("hex");
}

export async function readClaudeRole(
	configDir: string,
	name: string,
): Promise<ClaudeRoleState> {
	assertRoleName(name);
	const path = agentPath(configDir, name);
	const text = await readText(path);
	const hasDefault = isDefaultRole(name);
	const rulesPath = hasDefault ? settingsPath(configDir, name) : null;

	if (text === null) {
		const fields = hasDefault
			? {
					persona: CLAUDE_ROLE_DEFAULTS[name].persona,
					skills: [...CLAUDE_ROLE_DEFAULTS[name].skills],
					memory: CLAUDE_ROLE_DEFAULTS[name].memory,
				}
			: { persona: "", skills: [], memory: null };
		return {
			name,
			...fields,
			exists: false,
			hasDefault,
			customized: false,
			agentPath: path,
			settingsPath: rulesPath,
		};
	}

	const { persona, skills, memory } = parseRoleFile(text);
	let customized = false;
	if (hasDefault && rulesPath) {
		const rules = await readText(rulesPath);
		customized =
			text.replace(/\r\n/g, "\n") !== defaultRoleFileText(name) ||
			rules !== defaultRoleSettingsText(name);
	}
	return {
		name,
		persona,
		skills,
		memory,
		exists: true,
		hasDefault,
		customized,
		agentPath: path,
		settingsPath: rulesPath,
	};
}

/** Saves persona, skills and memory; other frontmatter keys are kept. */
export async function saveClaudeRole(
	configDir: string,
	name: string,
	fields: ClaudeRoleFields,
): Promise<ClaudeRoleState> {
	assertRoleName(name);
	const path = agentPath(configDir, name);
	const text = await readText(path);
	let entries = text === null ? null : parseRoleFile(text).entries;
	if (!entries || entries.length === 0) {
		entries = isDefaultRole(name)
			? baseEntries({
					name,
					description: CLAUDE_ROLE_DEFAULTS[name].description,
					color: CLAUDE_ROLE_DEFAULTS[name].color,
				})
			: baseEntries({
					name,
					description: `Organon role agent "${name}". Started by the owner with \`claude --agent ${name}\` from Organon; do not delegate to it from other sessions.`,
				});
	}
	await writeTextAtomic(path, renderRoleFile(entries, fields));
	return readClaudeRole(configDir, name);
}

/** Puts back the shipped agent file and rules file of a default role. */
export async function resetClaudeRole(
	configDir: string,
	name: string,
): Promise<ClaudeRoleState> {
	assertRoleName(name);
	if (!isDefaultRole(name)) {
		throw new Error(`Role ${name} has no default to reset to`);
	}
	await writeTextAtomic(agentPath(configDir, name), defaultRoleFileText(name));
	await writeTextAtomic(
		settingsPath(configDir, name),
		defaultRoleSettingsText(name),
	);
	return readClaudeRole(configDir, name);
}

/**
 * Writes the default roles that are missing. An existing file is never
 * replaced, except one still equal to what `roles/install.sh` installed.
 */
export async function seedClaudeRoles(configDir: string): Promise<string[]> {
	const written: string[] = [];
	for (const name of CLAUDE_ROLE_NAMES) {
		const agent = agentPath(configDir, name);
		const current = await readText(agent);
		if (current === null || sha256(current) === LEGACY_ROLE_FILE_SHA256[name]) {
			await writeTextAtomic(agent, defaultRoleFileText(name));
			written.push(agent);
		}
		const rules = settingsPath(configDir, name);
		if ((await readText(rules)) === null) {
			await writeTextAtomic(rules, defaultRoleSettingsText(name));
			written.push(rules);
		}
	}
	return written;
}

/** A label safe inside a plain YAML scalar: no `:`, `#` or quotes. */
function plainLabel(label: string): string {
	return label
		.replace(/[^\p{L}\p{N} ._-]/gu, " ")
		.replace(/\s+/g, " ")
		.trim();
}

/**
 * Makes sure `claude --agent <name> --settings <rules>` can start: writes the
 * default files of a shipped role, or an empty persona and no rules for a new
 * one. Existing files are left as they are.
 */
export async function ensureClaudeRoleFiles(
	configDir: string,
	name: string,
	label: string,
): Promise<void> {
	assertRoleName(name);
	const agent = agentPath(configDir, name);
	const rules = settingsPath(configDir, name);
	const shipped = isDefaultRole(name);
	if ((await readText(agent)) === null) {
		await writeTextAtomic(
			agent,
			shipped
				? defaultRoleFileText(name)
				: renderRoleFile(
						baseEntries({
							name,
							description: `Organon role agent "${plainLabel(label)}". Started by the owner with \`claude --agent ${name}\` from Organon; do not delegate to it from other sessions.`,
						}),
						{ persona: "", skills: [], memory: "local" },
					),
		);
	}
	if ((await readText(rules)) === null) {
		await writeTextAtomic(
			rules,
			shipped
				? defaultRoleSettingsText(name)
				: `${JSON.stringify({ permissions: {} }, null, 2)}\n`,
		);
	}
}

async function skillDirs(root: string): Promise<string[]> {
	let names: string[];
	try {
		names = await readdir(root);
	} catch {
		return [];
	}
	const found: string[] = [];
	for (const name of names) {
		if ((await readText(join(root, name, "SKILL.md"))) !== null) {
			found.push(name);
		}
	}
	return found;
}

async function readJson(path: string): Promise<unknown> {
	const text = await readText(path).catch(() => null);
	if (text === null) return null;
	try {
		return JSON.parse(text);
	} catch {
		return null;
	}
}

/** User skills and the skills of enabled plugins, as `skills:` names them. */
export async function listClaudeSkills(
	configDir: string,
): Promise<ClaudeSkill[]> {
	const skills: ClaudeSkill[] = (
		await skillDirs(join(configDir, "skills"))
	).map((name) => ({ name, source: "user" }));

	const settings = (await readJson(join(configDir, "settings.json"))) as {
		enabledPlugins?: Record<string, boolean>;
	} | null;
	const installed = (await readJson(
		join(configDir, "plugins", "installed_plugins.json"),
	)) as { plugins?: Record<string, Array<{ installPath?: string }>> } | null;
	for (const [id, installs] of Object.entries(installed?.plugins ?? {})) {
		if (settings?.enabledPlugins?.[id] !== true) continue;
		const installPath = installs[0]?.installPath;
		if (!installPath) continue;
		const plugin = id.split("@")[0];
		for (const skill of await skillDirs(join(installPath, "skills"))) {
			skills.push({ name: `${plugin}:${skill}`, source: "plugin" });
		}
	}
	return skills.sort((a, b) => a.name.localeCompare(b.name));
}
