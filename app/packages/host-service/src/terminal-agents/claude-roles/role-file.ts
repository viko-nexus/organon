export const CLAUDE_ROLE_MEMORY_SCOPES = ["local", "project", "user"] as const;

/** Claude Code's `memory` frontmatter scope for an agent. */
export type ClaudeRoleMemory = (typeof CLAUDE_ROLE_MEMORY_SCOPES)[number];

export interface ClaudeRoleFields {
	/** Markdown body of the agent file, without the generated skills section. */
	persona: string;
	skills: string[];
	memory: ClaudeRoleMemory | null;
}

/** One top-level frontmatter key with its continuation lines, kept verbatim. */
export interface FrontmatterEntry {
	key: string | null;
	lines: string[];
}

export interface ParsedRoleFile extends ClaudeRoleFields {
	entries: FrontmatterEntry[];
}

export const SKILL_NAME_PATTERN = /^[A-Za-z0-9][A-Za-z0-9._:-]*$/;

const KEY_LINE = /^([A-Za-z0-9_-]+):(.*)$/;
const SKILLS_START = "<!-- organon:skills -->";
const SKILLS_END = "<!-- /organon:skills -->";
const SKILLS_BLOCK =
	/\n*<!-- organon:skills -->[\s\S]*?<!-- \/organon:skills -->\n*/g;

function unquote(value: string): string {
	const trimmed = value.trim();
	const quote = trimmed[0];
	if ((quote === '"' || quote === "'") && trimmed.endsWith(quote)) {
		return trimmed.slice(1, -1);
	}
	return trimmed;
}

function parseEntries(lines: string[]): FrontmatterEntry[] {
	const entries: FrontmatterEntry[] = [];
	for (const line of lines) {
		const match = KEY_LINE.exec(line);
		if (match?.[1]) {
			entries.push({ key: match[1], lines: [line] });
			continue;
		}
		const last = entries.at(-1);
		if (last) last.lines.push(line);
		else entries.push({ key: null, lines: [line] });
	}
	return entries;
}

function entryValue(entry: FrontmatterEntry): string {
	const first = entry.lines[0] ?? "";
	return first.slice(first.indexOf(":") + 1).trim();
}

function readSkills(entry: FrontmatterEntry | undefined): string[] {
	if (!entry) return [];
	const value = entryValue(entry);
	let items: string[];
	if (value.startsWith("[")) {
		items = value.replace(/^\[|\]$/g, "").split(",");
	} else if (value) {
		items = value.split(",");
	} else {
		items = entry.lines
			.slice(1)
			.map((line) => /^\s*-\s*(.*)$/.exec(line)?.[1] ?? "");
	}
	return items.map(unquote).filter((item) => item.length > 0);
}

function readMemory(
	entry: FrontmatterEntry | undefined,
): ClaudeRoleMemory | null {
	if (!entry) return null;
	const value = unquote(entryValue(entry));
	return (CLAUDE_ROLE_MEMORY_SCOPES as readonly string[]).includes(value)
		? (value as ClaudeRoleMemory)
		: null;
}

/** Reads an agent file (`~/.claude/agents/<name>.md`): frontmatter + body. */
export function parseRoleFile(text: string): ParsedRoleFile {
	const normalized = text.replace(/\r\n/g, "\n");
	let entries: FrontmatterEntry[] = [];
	let body = normalized;
	if (normalized.startsWith("---\n")) {
		const lines = normalized.split("\n");
		const end = lines.indexOf("---", 1);
		if (end > 0) {
			entries = parseEntries(lines.slice(1, end));
			body = lines.slice(end + 1).join("\n");
		}
	}
	const byKey = (key: string) => entries.find((entry) => entry.key === key);
	return {
		entries,
		persona: body.replace(SKILLS_BLOCK, "\n").trim(),
		skills: readSkills(byKey("skills")),
		memory: readMemory(byKey("memory")),
	};
}

/**
 * Claude Code does not preload `skills` when the agent runs as the main
 * session (`claude --agent`), so the body also asks the agent to load them.
 */
export function skillsSection(skills: readonly string[]): string {
	const names = skills.map((skill) => `\`${skill}\``).join(", ");
	return [
		SKILLS_START,
		"## Skills",
		"",
		`At the start of a session, load each of these skills with the Skill tool: ${names}. Follow a skill whenever the work in front of you is what it covers.`,
		SKILLS_END,
	].join("\n");
}

/**
 * Writes an agent file. Frontmatter keys other than `skills` and `memory`
 * are kept as they are; those two are replaced in place or appended.
 */
export function renderRoleFile(
	entries: readonly FrontmatterEntry[],
	fields: ClaudeRoleFields,
): string {
	const skillsEntry: FrontmatterEntry | null =
		fields.skills.length > 0
			? {
					key: "skills",
					lines: ["skills:", ...fields.skills.map((skill) => `  - ${skill}`)],
				}
			: null;
	const memoryEntry: FrontmatterEntry | null = fields.memory
		? { key: "memory", lines: [`memory: ${fields.memory}`] }
		: null;

	const next: FrontmatterEntry[] = [];
	let placedSkills = false;
	let placedMemory = false;
	for (const entry of entries) {
		if (entry.key === "skills") {
			if (skillsEntry && !placedSkills) next.push(skillsEntry);
			placedSkills = true;
		} else if (entry.key === "memory") {
			if (memoryEntry && !placedMemory) next.push(memoryEntry);
			placedMemory = true;
		} else {
			next.push(entry);
		}
	}
	if (skillsEntry && !placedSkills) next.push(skillsEntry);
	if (memoryEntry && !placedMemory) next.push(memoryEntry);

	const frontmatter = next.flatMap((entry) => entry.lines).join("\n");
	const sections = [fields.persona.trim()];
	if (fields.skills.length > 0) sections.push(skillsSection(fields.skills));
	return `---\n${frontmatter}\n---\n\n${sections.join("\n\n")}\n`;
}

/** Frontmatter for a new agent file. */
export function baseEntries(meta: {
	name: string;
	description: string;
	color?: string;
}): FrontmatterEntry[] {
	const entries: FrontmatterEntry[] = [
		{ key: "name", lines: [`name: ${meta.name}`] },
		{ key: "description", lines: [`description: ${meta.description}`] },
	];
	if (meta.color) {
		entries.push({ key: "color", lines: [`color: ${meta.color}`] });
	}
	return entries;
}
