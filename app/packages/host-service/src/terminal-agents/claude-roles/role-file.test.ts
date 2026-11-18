import { describe, expect, it } from "bun:test";
import {
	baseEntries,
	parseRoleFile,
	renderRoleFile,
	skillsSection,
} from "./role-file";

const LEGACY = `---
name: tester
description: Organon role agent "Tester". Started with \`claude --agent tester\`.
color: yellow
---

You are the **Tester**.

## Limits

- Report, do not fix.
`;

describe("parseRoleFile", () => {
	it("reads a file without skills or memory", () => {
		const parsed = parseRoleFile(LEGACY);
		expect(parsed.skills).toEqual([]);
		expect(parsed.memory).toBeNull();
		expect(parsed.persona).toBe(
			"You are the **Tester**.\n\n## Limits\n\n- Report, do not fix.",
		);
		expect(parsed.entries.map((entry) => entry.key)).toEqual([
			"name",
			"description",
			"color",
		]);
	});

	it("reads block, inline and quoted skill lists", () => {
		const block = parseRoleFile(
			"---\nname: a\nskills:\n  - superpowers:brainstorming\n  - 'dataviz'\nmemory: local\n---\nBody\n",
		);
		expect(block.skills).toEqual(["superpowers:brainstorming", "dataviz"]);
		expect(block.memory).toBe("local");

		const inline = parseRoleFile(
			'---\nname: a\nskills: [one, "two"]\nmemory: user\n---\nBody\n',
		);
		expect(inline.skills).toEqual(["one", "two"]);
		expect(inline.memory).toBe("user");
	});

	it("ignores an unknown memory scope and keeps a file without frontmatter", () => {
		expect(parseRoleFile("---\nmemory: everywhere\n---\nx").memory).toBeNull();
		const plain = parseRoleFile("Just a persona.\n");
		expect(plain.entries).toEqual([]);
		expect(plain.persona).toBe("Just a persona.");
	});
});

describe("renderRoleFile", () => {
	it("writes skills, memory and the generated skills section", () => {
		const parsed = parseRoleFile(LEGACY);
		const text = renderRoleFile(parsed.entries, {
			persona: parsed.persona,
			skills: ["superpowers:verification-before-completion", "dataviz"],
			memory: "local",
		});
		expect(text).toContain(
			"color: yellow\nskills:\n  - superpowers:verification-before-completion\n  - dataviz\nmemory: local\n---\n",
		);
		expect(text).toContain(
			skillsSection(["superpowers:verification-before-completion", "dataviz"]),
		);
		expect(text.endsWith("<!-- /organon:skills -->\n")).toBe(true);
	});

	it("round-trips: the generated section is not part of the persona", () => {
		const fields = {
			persona: "Persona\n\n## Limits\n\n- none",
			skills: ["a", "b:c"],
			memory: "project" as const,
		};
		const text = renderRoleFile(
			baseEntries({ name: "x", description: "d" }),
			fields,
		);
		const parsed = parseRoleFile(text);
		expect(parsed.persona).toBe(fields.persona);
		expect(parsed.skills).toEqual(fields.skills);
		expect(parsed.memory).toBe("project");
		expect(renderRoleFile(parsed.entries, parsed)).toBe(text);
	});

	it("keeps other keys in place and drops skills and memory when cleared", () => {
		const source =
			"---\nname: x\nskills:\n  - a\ntools: Read, Grep\nmemory: user\nmodel: opus\n---\n\nBody\n";
		const parsed = parseRoleFile(source);
		const updated = renderRoleFile(parsed.entries, {
			persona: "Body",
			skills: ["b"],
			memory: null,
		});
		expect(updated).toBe(
			"---\nname: x\nskills:\n  - b\ntools: Read, Grep\nmodel: opus\n---\n\nBody\n\n" +
				`${skillsSection(["b"])}\n`,
		);
		const cleared = renderRoleFile(parsed.entries, {
			persona: "Body",
			skills: [],
			memory: null,
		});
		expect(cleared).toBe(
			"---\nname: x\ntools: Read, Grep\nmodel: opus\n---\n\nBody\n",
		);
	});
});
