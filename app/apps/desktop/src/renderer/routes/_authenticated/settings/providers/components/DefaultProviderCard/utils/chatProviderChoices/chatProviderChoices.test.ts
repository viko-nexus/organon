import { describe, expect, test } from "bun:test";
import { chatProviderChoices } from "./chatProviderChoices";

describe("chatProviderChoices", () => {
	test("one choice per chat CLI, skipping roles, custom providers and terminal-only CLIs", () => {
		const row = (presetId: string, label: string, extra = {}) => ({
			presetId,
			label,
			parentId: null,
			env: {},
			...extra,
		});
		const choices = chatProviderChoices(
			[
				row("claude", "Custom", { env: { ORGANON_PROVIDER_KEY: "a" } }),
				row("claude", "Claude Code"),
				row("claude", "Reviewer", { parentId: "p" }),
				row("claude", "Claude (work)"),
				row("codex", "Codex"),
				row("amp", "Amp"),
			],
			(presetId) => presetId !== "amp",
		);
		expect(choices).toEqual([
			{ presetId: "claude", label: "Claude Code" },
			{ presetId: "codex", label: "Codex" },
		]);
	});
});
