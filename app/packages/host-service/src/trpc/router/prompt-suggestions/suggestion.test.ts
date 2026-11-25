import { describe, expect, test } from "bun:test";
import { buildSuggestionPrompt, parseSuggestion } from "./suggestion";

describe("buildSuggestionPrompt", () => {
	test("gives the last exchange and asks for one short next message", () => {
		const prompt = buildSuggestionPrompt({
			userMessage: "rename the file",
			agentMessage: "Renamed. Shall I also update the date inside?",
		});
		expect(prompt).toContain("<user>\nrename the file\n</user>");
		expect(prompt).toContain("Shall I also update the date inside?");
		expect(prompt).toContain("NONE");
	});

	test("keeps the end of a long reply, where the question usually is", () => {
		const prompt = buildSuggestionPrompt({
			userMessage: "go",
			agentMessage: `${"x".repeat(10_000)}LAST LINE?`,
		});
		expect(prompt).toContain("LAST LINE?");
		expect(prompt.length).toBeLessThan(6_000);
	});
});

describe("parseSuggestion", () => {
	test("takes the first line, without quotes or a label", () => {
		expect(parseSuggestion('"ya, update tanggalnya juga"\n')).toBe(
			"ya, update tanggalnya juga",
		);
		expect(parseSuggestion("Suggestion: run the tests\nmore")).toBe(
			"run the tests",
		);
	});

	test("gives nothing for NONE, an empty answer or a rambling one", () => {
		expect(parseSuggestion("NONE")).toBeNull();
		expect(parseSuggestion("  \n ")).toBeNull();
		expect(parseSuggestion("x".repeat(300))).toBeNull();
	});
});
