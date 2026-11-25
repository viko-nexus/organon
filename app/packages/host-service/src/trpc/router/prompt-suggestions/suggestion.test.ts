import { describe, expect, test } from "bun:test";
import {
	buildSuggestionPrompt,
	parseSuggestion,
	suggestionSafeArgs,
} from "./suggestion";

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

describe("suggestionSafeArgs", () => {
	test("turns tools off or read-only for the chat providers", () => {
		expect(suggestionSafeArgs("claude")).toEqual(["--tools", ""]);
		expect(suggestionSafeArgs("codex")).toEqual(["--sandbox", "read-only"]);
		expect(suggestionSafeArgs("gemini")).toEqual(["--approval-mode", "plan"]);
		expect(suggestionSafeArgs("agy")).toEqual(["--mode", "plan"]);
		expect(suggestionSafeArgs("pi")).toEqual([]);
	});

	test("skips a preset with no known way to turn its tools off", () => {
		expect(suggestionSafeArgs("amp")).toBeNull();
	});
});

describe("parseSuggestion", () => {
	test("takes the last line, without quotes or a label", () => {
		expect(parseSuggestion('"ya, update tanggalnya juga"\n')).toBe(
			"ya, update tanggalnya juga",
		);
		expect(
			parseSuggestion("Loading skill caveman…\nSuggestion: run the tests\n"),
		).toBe("run the tests");
	});

	test("gives nothing for NONE, an empty answer or a rambling one", () => {
		expect(parseSuggestion("NONE")).toBeNull();
		expect(parseSuggestion("  \n ")).toBeNull();
		expect(parseSuggestion("x".repeat(300))).toBeNull();
	});
});
