import { describe, expect, test } from "bun:test";
import { terminalFileMention } from "./terminalFileMention";

const icons = { fileIconUrl: (name: string) => `icons/${name}` };

describe("terminalFileMention", () => {
	test("a plain path is @path", () => {
		expect(terminalFileMention("src/app.ts", icons, []).serialized).toBe(
			"@src/app.ts",
		);
	});

	test("a path with a space is quoted", () => {
		expect(terminalFileMention("docs/my notes.md", icons, []).serialized).toBe(
			'@"docs/my notes.md"',
		);
	});

	test("a path that spells a plugin name is quoted, so it reads back as a file", () => {
		const chip = terminalFileMention("github", icons, ["github", "linear"]);
		expect(chip.serialized).toBe('@"github"');
		expect(chip.label).toBe("github");
	});
});
