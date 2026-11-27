import { describe, expect, it } from "bun:test";
import { CLAUDE_ROLE_DEFAULTS, CLAUDE_ROLE_NAMES } from "./role-defaults";

/** The ten parts of a role prompt, in order (docs/plan/phase-08-role-prompts-v2.md). */
const PARTS = [
	"**Job:**",
	"## Inputs",
	"## Steps",
	"## Approval gates",
	"## Result",
	"## Done when",
	"## When you are stuck",
	"## Saving tokens",
	"## Memory",
	"## Limits",
];

describe("role defaults", () => {
	it.each([
		...CLAUDE_ROLE_NAMES,
	])("%s's persona has the ten parts in order", (name) => {
		const persona = CLAUDE_ROLE_DEFAULTS[name].persona;
		const at = PARTS.map((part) => persona.indexOf(part));
		expect(at.every((index) => index >= 0)).toBe(true);
		expect([...at].sort((a, b) => a - b)).toEqual(at);
		expect(persona).toContain("**Result:**");
	});
});
