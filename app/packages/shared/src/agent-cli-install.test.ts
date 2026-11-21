import { describe, expect, test } from "bun:test";
import { agentCliInstallCommand } from "./agent-cli-install";

describe("agentCliInstallCommand", () => {
	test("names the official install command of the CLIs Organon chats with", () => {
		expect(agentCliInstallCommand("claude")).toBe(
			"npm i -g @anthropic-ai/claude-code@latest",
		);
		expect(agentCliInstallCommand("codex")).toBe(
			"npm i -g @openai/codex@latest",
		);
		expect(agentCliInstallCommand("gemini")).toBe(
			"npm i -g @google/gemini-cli@latest",
		);
		expect(agentCliInstallCommand("opencode")).toBe(
			"npm i -g opencode-ai@latest",
		);
	});

	test("has nothing for a CLI it does not know", () => {
		expect(agentCliInstallCommand("vibe")).toBeNull();
	});
});
